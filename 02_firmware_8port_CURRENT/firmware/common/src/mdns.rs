//! A small mDNS / DNS-SD responder, so the board can be found as `eav-arc-xxxx.local` and as a
//! `_eav-arc._udp` service. Packets in, packets out: no sockets here.
//!
//! The host name comes from the chip's ID, so names are unique and there is no conflict probing.

pub const GROUP: [u8; 4] = [224, 0, 0, 251];
pub const PORT: u16 = 5353;
pub const SERVICE: &str = "_eav-arc._udp.local";
const ENUM: &str = "_services._dns-sd._udp.local";
const TTL: u32 = 120;

pub mod rtype {
    pub const A: u16 = 1;
    pub const PTR: u16 = 12;
    pub const TXT: u16 = 16;
    pub const AAAA: u16 = 28;
    pub const SRV: u16 = 33;
    pub const NSEC: u16 = 47;
    pub const ANY: u16 = 255;
}

/// A name as dotted text.
#[derive(Clone, Copy)]
pub struct Name {
    b: [u8; 128],
    n: usize,
}

impl Name {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
    pub fn is(&self, s: &str) -> bool {
        self.as_str().eq_ignore_ascii_case(s)
    }
}

/// Read a name at `at`, following compression. Returns it and where the packet continues.
pub fn read_name(p: &[u8], mut at: usize) -> Option<(Name, usize)> {
    let mut out = Name { b: [0; 128], n: 0 };
    let mut after = None;
    for _ in 0..40 {
        let l = *p.get(at)? as usize;
        if l == 0 {
            return Some((out, after.unwrap_or(at + 1)));
        }
        if l & 0xC0 == 0xC0 {
            after = after.or(Some(at + 2));
            at = (l & 0x3F) << 8 | *p.get(at + 1)? as usize;
            continue;
        }
        if l > 63 {
            return None;
        }
        let label = p.get(at + 1..at + 1 + l)?;
        if out.n != 0 {
            *out.b.get_mut(out.n)? = b'.';
            out.n += 1;
        }
        out.b.get_mut(out.n..out.n + l)?.copy_from_slice(label);
        out.n += l;
        at += 1 + l;
    }
    None // compression loop
}

fn be16(p: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(i)?, *p.get(i + 1)?]))
}

struct Out<'a> {
    b: &'a mut [u8],
    n: usize,
    ok: bool,
}

impl Out<'_> {
    fn put(&mut self, d: &[u8]) {
        match self.b.get_mut(self.n..self.n + d.len()) {
            Some(s) => {
                s.copy_from_slice(d);
                self.n += d.len();
            }
            None => self.ok = false,
        }
    }
    fn u16(&mut self, v: u16) {
        self.put(&v.to_be_bytes());
    }
    fn name(&mut self, parts: &[&str]) {
        for l in parts.iter().flat_map(|p| p.split('.')) {
            self.put(&[l.len() as u8]);
            self.put(l.as_bytes());
        }
        self.put(&[0]);
    }
    /// A record: `rdata` writes the data, its length is filled in after.
    fn record(&mut self, name: &[&str], ty: u16, class: u16, ttl: u32, rdata: impl FnOnce(&mut Self)) {
        self.name(name);
        self.u16(ty);
        self.u16(class);
        self.put(&ttl.to_be_bytes());
        let at = self.n;
        self.u16(0);
        rdata(self);
        if self.ok {
            let len = (self.n - at - 2) as u16;
            self.b[at..at + 2].copy_from_slice(&len.to_be_bytes());
        }
    }
}

const R_A: u8 = 1;
const R_PTR: u8 = 2;
const R_SRV: u8 = 4;
const R_TXT: u8 = 8;
const R_ENUM: u8 = 16;
const R_NSEC: u8 = 32;

pub struct Responder<'a> {
    /// Without `.local`.
    pub host: &'a str,
    pub ip: [u8; 4],
    /// Port in the SRV record.
    pub port: u16,
    pub txt: &'a [&'a str],
}

/// Where a reply goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Group,
    /// Straight back to whoever asked.
    Sender,
}

impl Responder<'_> {
    /// Unasked announcement of everything. `ttl0` says goodbye.
    pub fn announce(&self, out: &mut [u8]) -> usize {
        self.build(out, 0, None, R_PTR | R_SRV | R_TXT | R_A, 0, false)
    }

    /// Answer a query, if it is about us. Returns the reply length and where to send it.
    pub fn answer(&self, q: &[u8], from_port: u16, out: &mut [u8]) -> Option<(usize, To)> {
        if q.len() < 12 || q[2] & 0xF8 != 0 {
            return None; // a response, or not a standard query
        }
        let id = be16(q, 0)?;
        let mut at = 12;
        let mut want = 0u8;
        let mut all_qu = true;
        let mut first: Option<(usize, usize)> = None;
        for _ in 0..be16(q, 4)?.min(32) {
            let start = at;
            let (name, next) = read_name(q, at)?;
            let ty = be16(q, next)?;
            let class = be16(q, next + 2)?;
            at = next + 4;
            let is = |t: u16| ty == t || ty == rtype::ANY;
            let mut w = 0;
            if class & 0x7FFF == 1 || class & 0x7FFF == 255 {
                if name.is(SERVICE) && is(rtype::PTR) {
                    w |= R_PTR;
                } else if name.is(ENUM) && is(rtype::PTR) {
                    w |= R_ENUM;
                } else if self.is_host(&name) {
                    if is(rtype::A) {
                        w |= R_A;
                    }
                    if ty == rtype::AAAA {
                        w |= R_NSEC; // "there is no AAAA", so the asker need not wait
                    }
                } else if self.is_instance(&name) {
                    if is(rtype::SRV) {
                        w |= R_SRV;
                    }
                    if is(rtype::TXT) {
                        w |= R_TXT;
                    }
                }
            }
            if w != 0 {
                want |= w;
                all_qu &= class & 0x8000 != 0;
                first = first.or(Some((start, at)));
            }
        }
        let (qs, qe) = first?;
        let extra = if want & R_PTR != 0 {
            R_SRV | R_TXT | R_A
        } else if want & R_SRV != 0 {
            R_A
        } else {
            0
        } & !want;
        // Not from port 5353: a plain DNS client, which wants its ID and question back.
        let legacy = from_port != PORT;
        // Its question may use compression, so only copy it when it stands alone at the front.
        let question = (legacy && qs == 12).then(|| &q[qs..qe]);
        let n = self.build(out, if legacy { id } else { 0 }, question, want, extra, legacy);
        (n > 0).then_some((n, if legacy || all_qu { To::Sender } else { To::Group }))
    }

    fn is_host(&self, n: &Name) -> bool {
        let s = n.as_str();
        s.len() == self.host.len() + 6 && s.is_char_boundary(self.host.len()) && {
            let (h, l) = s.split_at(self.host.len());
            h.eq_ignore_ascii_case(self.host) && l.eq_ignore_ascii_case(".local")
        }
    }

    fn is_instance(&self, n: &Name) -> bool {
        let s = n.as_str();
        s.len() == self.host.len() + 1 + SERVICE.len() && s.is_char_boundary(self.host.len()) && {
            let (h, l) = s.split_at(self.host.len());
            h.eq_ignore_ascii_case(self.host) && l.starts_with('.') && l[1..].eq_ignore_ascii_case(SERVICE)
        }
    }

    fn build(&self, out: &mut [u8], id: u16, question: Option<&[u8]>, answers: u8, extra: u8, legacy: bool) -> usize {
        let mut o = Out { b: out, n: 0, ok: true };
        o.u16(id);
        o.u16(0x8400); // response, authoritative
        o.u16(question.is_some() as u16);
        o.u16(answers.count_ones() as u16);
        o.u16(0);
        o.u16(extra.count_ones() as u16);
        if let Some(q) = question {
            o.put(q);
        }
        let ttl = if legacy { 10 } else { TTL };
        // Records only we own carry the cache-flush bit, except to plain DNS clients.
        let own = if legacy { 1 } else { 0x8001 };
        for set in [answers, extra] {
            if set & R_PTR != 0 {
                o.record(&[SERVICE], rtype::PTR, 1, ttl, |o| o.name(&[self.host, SERVICE]));
            }
            if set & R_ENUM != 0 {
                o.record(&[ENUM], rtype::PTR, 1, ttl, |o| o.name(&[SERVICE]));
            }
            if set & R_SRV != 0 {
                o.record(&[self.host, SERVICE], rtype::SRV, own, ttl, |o| {
                    o.u16(0);
                    o.u16(0);
                    o.u16(self.port);
                    o.name(&[self.host, "local"]);
                });
            }
            if set & R_TXT != 0 {
                o.record(&[self.host, SERVICE], rtype::TXT, own, ttl, |o| {
                    for t in self.txt {
                        o.put(&[t.len() as u8]);
                        o.put(t.as_bytes());
                    }
                    if self.txt.is_empty() {
                        o.put(&[0]);
                    }
                });
            }
            if set & R_A != 0 {
                o.record(&[self.host, "local"], rtype::A, own, ttl, |o| o.put(&self.ip));
            }
            if set & R_NSEC != 0 {
                o.record(&[self.host, "local"], rtype::NSEC, own, ttl, |o| {
                    o.name(&[self.host, "local"]);
                    o.put(&[0, 1, 0x40]); // only type A exists
                });
            }
        }
        if o.ok {
            o.n
        } else {
            0
        }
    }
}

/// A PTR question for our service, for tools on the computer.
pub fn service_query(out: &mut [u8]) -> usize {
    let mut o = Out { b: out, n: 0, ok: true };
    o.put(&[0x45, 0x41, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    o.name(&[SERVICE]);
    o.u16(rtype::PTR);
    o.u16(1);
    o.n
}

/// Call `f(name, type, data)` for every record of a response.
pub fn records<'a>(p: &'a [u8], mut f: impl FnMut(&Name, u16, &'a [u8])) -> Option<()> {
    if p.len() < 12 || p[2] & 0x80 == 0 {
        return None;
    }
    let mut at = 12;
    for _ in 0..be16(p, 4)? {
        at = read_name(p, at)?.1 + 4;
    }
    for _ in 0..be16(p, 6)? as u32 + be16(p, 8)? as u32 + be16(p, 10)? as u32 {
        let (name, next) = read_name(p, at)?;
        let len = be16(p, next + 8)? as usize;
        f(&name, be16(p, next)?, p.get(next + 10..next + 10 + len)?);
        at = next + 10 + len;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Responder<'static> = Responder { host: "eav-arc-1234", ip: [192, 0, 2, 10], port: 4210, txt: &["fw=0.2", "ota=4211"] };

    fn query(name: &str, ty: u16, class: u16) -> Vec<u8> {
        let mut b = [0u8; 300];
        let mut o = Out { b: &mut b, n: 0, ok: true };
        o.put(&[0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        o.name(&[name]);
        o.u16(ty);
        o.u16(class);
        let n = o.n;
        b[..n].to_vec()
    }
    fn types(p: &[u8]) -> Vec<(String, u16, Vec<u8>)> {
        let mut v = vec![];
        records(p, |n, t, d| v.push((n.as_str().to_string(), t, d.to_vec()))).unwrap();
        v
    }

    #[test]
    fn host_lookup_multicast() {
        let mut out = [0u8; 512];
        let (n, to) = R.answer(&query("EAV-arc-1234.local", rtype::A, 1), 5353, &mut out).unwrap();
        assert_eq!(to, To::Group);
        assert_eq!(&out[..2], &[0, 0]);
        assert_eq!(types(&out[..n]), vec![("eav-arc-1234.local".into(), rtype::A, vec![192, 0, 2, 10])]);
    }

    #[test]
    fn unicast_and_legacy() {
        let mut out = [0u8; 512];
        let (_, to) = R.answer(&query("eav-arc-1234.local", rtype::A, 0x8001), 5353, &mut out).unwrap();
        assert_eq!(to, To::Sender);
        let mut q = [0u8; 100];
        let l = service_query(&mut q);
        let (n, to) = R.answer(&q[..l], 50_000, &mut out).unwrap();
        assert_eq!(to, To::Sender);
        assert_eq!(&out[..2], &[0x45, 0x41]);
        assert_eq!(out[5], 1); // question echoed
        let t: Vec<u16> = types(&out[..n]).iter().map(|r| r.1).collect();
        assert_eq!(t, vec![rtype::PTR, rtype::SRV, rtype::TXT, rtype::A]);
    }

    #[test]
    fn no_ipv6() {
        let mut out = [0u8; 512];
        let (n, _) = R.answer(&query("eav-arc-1234.local", rtype::AAAA, 1), 5353, &mut out).unwrap();
        assert_eq!(types(&out[..n])[0].1, rtype::NSEC);
    }

    #[test]
    fn browse_enum_and_instance() {
        let mut out = [0u8; 512];
        let (n, _) = R.answer(&query(ENUM, rtype::PTR, 1), 5353, &mut out).unwrap();
        assert_eq!(read_name(&types(&out[..n])[0].2, 0).unwrap().0.as_str(), SERVICE);
        let (n, _) = R.answer(&query("eav-arc-1234._eav-arc._udp.local", rtype::ANY, 1), 5353, &mut out).unwrap();
        let t = types(&out[..n]);
        assert_eq!(t.iter().map(|r| r.1).collect::<Vec<_>>(), vec![rtype::SRV, rtype::TXT, rtype::A]);
        assert_eq!(&t[0].2[4..6], &4210u16.to_be_bytes());
    }

    #[test]
    fn ignores_others_and_rubbish() {
        let mut out = [0u8; 512];
        assert!(R.answer(&query("printer.local", rtype::A, 1), 5353, &mut out).is_none());
        assert!(R.answer(&query("_ipp._tcp.local", rtype::PTR, 1), 5353, &mut out).is_none());
        let n = R.announce(&mut out);
        let resp = out[..n].to_vec();
        assert!(R.answer(&resp, 5353, &mut out).is_none());
        // Compression loop, cut-off packets, random bytes.
        let mut l = query("x.local", 1, 1);
        l.truncate(12);
        l.extend([0xC0, 12, 0, 1, 0, 1]);
        assert!(R.answer(&l, 5353, &mut out).is_none());
        let q = query("eav-arc-1234.local", rtype::A, 1);
        for i in 0..q.len() {
            assert!(R.answer(&q[..i], 5353, &mut out).is_none());
        }
        let mut x = 1u32;
        for len in 0..600usize {
            let mut p: Vec<u8> = (0..len).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
            if len > 6 { p[2] = 0; p[4] = 0; p[5] = 9; }
            let _ = R.answer(&p, 5353, &mut out);
            let _ = records(&p, |_, _, _| {});
        }
    }

    #[test]
    fn compressed_question() {
        // Two questions, the second pointing into the first.
        let mut q = query(SERVICE, rtype::PTR, 1);
        q[5] = 2;
        q.push(12);
        q.extend(b"eav-arc-1234");
        q.extend([0xC0, 12, 0, 33, 0, 1]);
        let mut out = [0u8; 512];
        let (n, _) = R.answer(&q, 5353, &mut out).unwrap();
        assert_eq!(types(&out[..n]).len(), 4);
    }
}
