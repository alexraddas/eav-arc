//! The HTTP API's requests: parsing without allocation, so it can be tested on the computer.
//! The answers are written by the parent (`parent/src/api.rs`). Described in `API.md`.

use core::fmt::Write;

use crate::cec;
use crate::ctl::Source;
use crate::eav::MAX_CHANNEL;

pub const PORT: u16 = 80;
pub const MAX_DELAY_MS: u16 = 500;
/// Longest body accepted.
pub const MAX_BODY: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Put,
    Post,
    Other,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Head<'a> {
    pub method: Method,
    pub path: &'a str,
    /// The body is declared as JSON. Asked of every change: a web page from elsewhere can't send
    /// that without the browser asking us first, which we never answer.
    pub json: bool,
    pub body_len: usize,
    /// Where the body starts.
    pub len: usize,
}

/// An HTTP status and what to say with it.
pub type Refusal = (u16, &'static str);

/// Parse the head of a request. `Ok(None)` while it is incomplete.
pub fn parse_head(b: &[u8]) -> Result<Option<Head<'_>>, Refusal> {
    const BAD: Refusal = (400, "bad request");
    let Some(end) = b.windows(4).position(|w| w == b"\r\n\r\n") else { return Ok(None) };
    let text = core::str::from_utf8(&b[..end]).map_err(|_| BAD)?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next().ok_or(BAD)?.split(' ');
    let (Some(m), Some(target), Some(v), None) = (first.next(), first.next(), first.next(), first.next()) else { return Err(BAD) };
    if !v.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Err(BAD);
    }
    let method = match m {
        "GET" => Method::Get,
        "PUT" => Method::Put,
        "POST" => Method::Post,
        _ => Method::Other,
    };
    let mut h = Head { method, path: target.split('?').next().unwrap_or(target), json: false, body_len: 0, len: end + 4 };
    for l in lines {
        let (name, value) = l.split_once(':').ok_or(BAD)?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            h.body_len = value.parse().map_err(|_| BAD)?;
            if h.body_len > MAX_BODY {
                return Err((413, "body too long"));
            }
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err((411, "send a Content-Length"));
        } else if name.eq_ignore_ascii_case("content-type") {
            h.json = value.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json");
        }
    }
    Ok(Some(h))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Status,
    Bridges,
    /// Slot 0 to 7.
    Port(usize),
    SetPort(usize),
    Replug(usize),
    Cec(usize),
    Save,
}

pub fn route(h: &Head) -> Result<Route, Refusal> {
    const NOT_FOUND: Refusal = (404, "not found");
    let path = h.path.strip_prefix("/api/v1/").ok_or(NOT_FOUND)?;
    let mut parts = path.split('/');
    let (a, b, c, None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(NOT_FOUND) };
    let slot = |n: &str| match n.as_bytes() {
        [d @ b'1'..=b'8'] => Ok((d - b'1') as usize),
        _ => Err((404, "ports are 1 to 8")),
    };
    let (want, r) = match (a, b, c) {
        (Some("status"), None, None) => (Method::Get, Route::Status),
        (Some("bridges"), None, None) => (Method::Get, Route::Bridges),
        (Some("save"), None, None) => (Method::Post, Route::Save),
        (Some("ports"), Some(n), None) if h.method == Method::Get => (Method::Get, Route::Port(slot(n)?)),
        (Some("ports"), Some(n), None) => (Method::Put, Route::SetPort(slot(n)?)),
        (Some("ports"), Some(n), Some("replug")) => (Method::Post, Route::Replug(slot(n)?)),
        (Some("ports"), Some(n), Some("cec")) => (Method::Post, Route::Cec(slot(n)?)),
        _ => return Err(NOT_FOUND),
    };
    if h.method != want {
        return Err((405, "method not allowed"));
    }
    if want != Method::Get && !h.json {
        return Err((415, "send Content-Type: application/json"));
    }
    Ok(r)
}

/// What to change on a port. Fields left out stay as they are.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PortChange {
    /// 0 = off.
    pub channel: Option<u16>,
    pub delay_ms: Option<u16>,
    pub source: Option<Source>,
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn space(&mut self) {
        while let [b' ' | b'\t' | b'\r' | b'\n', rest @ ..] = self.0 {
            self.0 = rest;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        match self.0 {
            [f, rest @ ..] if *f == c => {
                self.0 = rest;
                true
            }
            _ => false,
        }
    }
    /// A string without escapes: none of ours need them.
    fn string(&mut self) -> Option<&'a str> {
        if !self.eat(b'"') {
            return None;
        }
        let n = self.0.iter().position(|&c| c == b'"')?;
        let (s, rest) = self.0.split_at(n);
        self.0 = &rest[1..];
        if s.contains(&b'\\') {
            return None;
        }
        core::str::from_utf8(s).ok()
    }
    /// A whole number, not negative.
    fn number(&mut self) -> Option<u16> {
        self.space();
        let n = self.0.iter().position(|c| !c.is_ascii_digit()).unwrap_or(self.0.len());
        let (d, rest) = self.0.split_at(n);
        if matches!(rest, [b'.' | b'e' | b'E', ..]) {
            return None;
        }
        self.0 = rest;
        core::str::from_utf8(d).ok()?.parse().ok()
    }
}

/// Parse `{"channel": 3, "delay_ms": 20, "source": "link"}`, any of them.
pub fn parse_change(body: &[u8]) -> Result<PortChange, &'static str> {
    const BAD: &str = "not the JSON object expected";
    let mut c = Cursor(body);
    let mut out = PortChange::default();
    if !c.eat(b'{') {
        return Err(BAD);
    }
    if !c.eat(b'}') {
        loop {
            let key = c.string().ok_or(BAD)?;
            if !c.eat(b':') {
                return Err(BAD);
            }
            match key {
                "channel" => out.channel = Some(c.number().filter(|&n| n <= MAX_CHANNEL).ok_or("channel is 0 (off) to 9999")?),
                "delay_ms" => out.delay_ms = Some(c.number().filter(|&n| n <= MAX_DELAY_MS).ok_or("delay_ms is 0 to 500")?),
                "source" => {
                    out.source = Some(match c.string() {
                        Some("link") => Source::Link,
                        Some("tone") => Source::Tone,
                        Some("silence") => Source::Silence,
                        _ => return Err("source is link, tone or silence"),
                    })
                }
                _ => return Err("only channel, delay_ms and source can be set"),
            }
            if c.eat(b',') {
                continue;
            }
            if c.eat(b'}') {
                break;
            }
            return Err(BAD);
        }
    }
    c.space();
    if !c.0.is_empty() {
        return Err(BAD);
    }
    if out == PortChange::default() {
        return Err("nothing to change");
    }
    Ok(out)
}

/// A CEC request: ARC, or a message to send.
#[derive(Debug, PartialEq, Eq)]
pub enum CecRequest {
    Arc(bool),
    /// To this address: opcode and arguments.
    Send(u8, heapless::Vec<u8, 15>),
}

/// A command by name (see `API.md`), or `None`.
pub fn cec_command(name: &str) -> Option<CecRequest> {
    match name {
        "arc_on" => return Some(CecRequest::Arc(true)),
        "arc_off" => return Some(CecRequest::Arc(false)),
        _ => {}
    }
    let mut v = heapless::Vec::new();
    match name {
        "standby" => v.push(cec::op::STANDBY).ok()?,
        _ => v.extend_from_slice(&[cec::op::USER_CONTROL_PRESSED, cec::key_code(name)?]).ok()?,
    }
    Some(CecRequest::Send(cec::AUDIO_SYSTEM, v))
}

/// Bytes in hex, with or without spaces or colons between them.
pub fn hex_bytes(s: &str) -> Option<heapless::Vec<u8, 15>> {
    let mut v = heapless::Vec::new();
    for part in s.split([' ', ':']).filter(|p| !p.is_empty()) {
        if part.len() % 2 != 0 || !part.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        for i in (0..part.len()).step_by(2) {
            v.push(u8::from_str_radix(&part[i..i + 2], 16).ok()?).ok()?;
        }
    }
    (!v.is_empty()).then_some(v)
}

/// Parse `{"command": "volume_up"}` or `{"data": "71", "to": 5}`.
pub fn parse_cec(body: &[u8]) -> Result<CecRequest, &'static str> {
    const BAD: &str = "not the JSON object expected";
    let mut c = Cursor(body);
    let (mut command, mut data, mut to) = (None, None, None);
    if !c.eat(b'{') {
        return Err(BAD);
    }
    loop {
        let key = c.string().ok_or(BAD)?;
        if !c.eat(b':') {
            return Err(BAD);
        }
        match key {
            "command" => command = Some(cec_command(c.string().ok_or(BAD)?).ok_or("unknown command")?),
            "data" => data = Some(c.string().and_then(hex_bytes).ok_or("data is 1 to 15 bytes in hex: opcode, then arguments")?),
            "to" => to = Some(c.number().filter(|&n| n <= 15).ok_or("to is a CEC address, 0 to 15")? as u8),
            _ => return Err("only command, data and to are known"),
        }
        if c.eat(b',') {
            continue;
        }
        if c.eat(b'}') {
            break;
        }
        return Err(BAD);
    }
    c.space();
    if !c.0.is_empty() {
        return Err(BAD);
    }
    match (command, data, to) {
        (Some(r), None, None) => Ok(r),
        (None, Some(d), to) => Ok(CecRequest::Send(to.unwrap_or(cec::AUDIO_SYSTEM), d)),
        _ => Err("send either command, or data with an optional to"),
    }
}

/// Write `s` as a JSON string.
pub fn json_str(out: &mut impl Write, s: &str) -> core::fmt::Result {
    out.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.write_char('\\')?;
                out.write_char(c)?;
            }
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
            c => out.write_char(c)?,
        }
    }
    out.write_char('"')
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        504 => "Gateway Timeout",
        _ => "Internal Server Error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(req: &str) -> Result<Route, u16> {
        let h = parse_head(req.as_bytes()).map_err(|e| e.0)?.expect("complete");
        route(&h).map_err(|e| e.0)
    }

    #[test]
    fn heads() {
        let r = b"PUT /api/v1/ports/3?x=1 HTTP/1.1\r\nHost: a:80\r\ncontent-type: application/json; charset=utf-8\r\nContent-Length: 13\r\n\r\n{\"channel\":3}";
        let h = parse_head(r).unwrap().unwrap();
        assert_eq!((h.method, h.path, h.json, h.body_len), (Method::Put, "/api/v1/ports/3", true, 13));
        assert_eq!(&r[h.len..], b"{\"channel\":3}");
        for n in 0..h.len {
            assert_eq!(parse_head(&r[..n]).unwrap(), None, "cut at {n}");
        }
        for (bad, code) in [
            ("GET\r\n\r\n", 400),
            ("GET x HTTP/1.1\r\n\r\n", 400),
            ("GET / HTTP/2\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nnonsense\r\n\r\n", 400),
            ("PUT / HTTP/1.1\r\nContent-Length: -1\r\n\r\n", 400),
            ("PUT / HTTP/1.1\r\nContent-Length: 257\r\n\r\n", 413),
            ("PUT / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", 411),
        ] {
            assert_eq!(parse_head(bad.as_bytes()).unwrap_err().0, code, "{bad}");
        }
        assert_eq!(parse_head(b"GET /\xff HTTP/1.1\r\n\r\n").unwrap_err().0, 400);
    }

    #[test]
    fn routes() {
        const J: &str = "Content-Type: application/json\r\n";
        assert_eq!(go("GET /api/v1/status HTTP/1.1\r\n\r\n"), Ok(Route::Status));
        assert_eq!(go("GET /api/v1/bridges HTTP/1.0\r\n\r\n"), Ok(Route::Bridges));
        assert_eq!(go("GET /api/v1/ports/8 HTTP/1.1\r\n\r\n"), Ok(Route::Port(7)));
        assert_eq!(go(&format!("PUT /api/v1/ports/1 HTTP/1.1\r\n{J}\r\n")), Ok(Route::SetPort(0)));
        assert_eq!(go(&format!("POST /api/v1/ports/2/replug HTTP/1.1\r\n{J}\r\n")), Ok(Route::Replug(1)));
        assert_eq!(go(&format!("POST /api/v1/save HTTP/1.1\r\n{J}\r\n")), Ok(Route::Save));
        // What a web page elsewhere could send without asking.
        assert_eq!(go("POST /api/v1/save HTTP/1.1\r\nContent-Type: text/plain\r\n\r\n"), Err(415));
        assert_eq!(go("POST /api/v1/save HTTP/1.1\r\n\r\n"), Err(415));
        assert_eq!(go("GET /api/v1/save HTTP/1.1\r\n\r\n"), Err(405));
        assert_eq!(go("OPTIONS /api/v1/ports/1 HTTP/1.1\r\n\r\n"), Err(405));
        for p in ["/", "/api/v1/", "/api/v1/ports", "/api/v1/ports/0", "/api/v1/ports/9", "/api/v1/ports/12", "/api/v1/status/", "/api/v1/ports/1/replug/x"] {
            assert_eq!(go(&format!("GET {p} HTTP/1.1\r\n\r\n")), Err(404), "{p}");
        }
    }

    #[test]
    fn changes() {
        assert_eq!(parse_change(b" { \"channel\" : 3 , \"delay_ms\":500,\"source\":\"tone\"}\n"), Ok(PortChange { channel: Some(3), delay_ms: Some(500), source: Some(Source::Tone) }));
        assert_eq!(parse_change(b"{\"channel\":0}").unwrap().channel, Some(0));
        for bad in [
            "", "{", "{}", "[]", "null", "{\"channel\"}", "{\"channel\":}", "{\"channel\":-1}", "{\"channel\":1.5}", "{\"channel\":1e3}", "{\"channel\":10000}",
            "{\"channel\":99999999999}", "{\"channel\":\"3\"}", "{\"channel\":3,}", "{\"channel\":3}x", "{\"channel\":3", "{\"delay_ms\":501}", "{\"chanel\":3}",
            "{\"source\":\"radio\"}", "{\"source\":\"li\\nk\"}",
        ] {
            assert!(parse_change(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn cec_requests() {
        let send = |to, b: &[u8]| Ok(CecRequest::Send(to, heapless::Vec::from_slice(b).unwrap()));
        assert_eq!(parse_cec(b"{\"command\":\"volume_up\"}"), send(5, &[0x44, 0x41]));
        assert_eq!(parse_cec(b"{\"command\":\"standby\"}"), send(5, &[0x36]));
        assert_eq!(parse_cec(b"{\"command\":\"arc_off\"}"), Ok(CecRequest::Arc(false)));
        assert_eq!(parse_cec(b"{\"data\":\"71\"}"), send(5, &[0x71]));
        assert_eq!(parse_cec(b"{ \"to\": 15, \"data\": \"84 00:00 05\" }"), send(15, &[0x84, 0, 0, 5]));
        assert_eq!(parse_cec(b"{\"data\":\"000102030405060708090a0b0c0d0E\"}").is_ok(), true);
        for bad in [
            "", "{}", "{\"command\":\"explode\"}", "{\"command\":3}", "{\"to\":5}", "{\"data\":\"\"}", "{\"data\":\"7\"}", "{\"data\":\"+1\"}", "{\"data\":\"\u{e9}\"}",
            "{\"data\":\"000102030405060708090a0b0c0d0e0f\"}", "{\"data\":\"71\",\"to\":16}", "{\"data\":\"71\",\"command\":\"standby\"}", "{\"command\":\"standby\",\"to\":0}",
        ] {
            assert!(parse_cec(bad.as_bytes()).is_err(), "{bad}");
        }
        assert_eq!(go("POST /api/v1/ports/4/cec HTTP/1.1\r\nContent-Type: application/json\r\n\r\n"), Ok(Route::Cec(3)));
    }

    #[test]
    fn strings() {
        let mut s = String::new();
        json_str(&mut s, "a\"b\\c\n\u{e9}").unwrap();
        assert_eq!(s, "\"a\\\"b\\\\c\\u000a\u{e9}\"");
    }
}
