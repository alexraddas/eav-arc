//! HDMI-CEC messages and what our "TV" says. The wire timing lives in the port firmware; this
//! part only decides what to send, so it can be tested on the computer.
//!
//! The board plays the TV (logical address 0, physical address 0.0.0.0). The amp is the audio
//! system (logical address 5). For ARC the TV asks the amp to start ARC, the amp answers with
//! Initiate ARC and the TV confirms with Report ARC Initiated.

use core::fmt::Write;

pub const TV: u8 = 0;
pub const AUDIO_SYSTEM: u8 = 5;
pub const BROADCAST: u8 = 15;
pub const MAX_LEN: usize = 16;

pub mod op {
    pub const FEATURE_ABORT: u8 = 0x00;
    pub const IMAGE_VIEW_ON: u8 = 0x04;
    pub const TEXT_VIEW_ON: u8 = 0x0D;
    pub const STANDBY: u8 = 0x36;
    pub const SET_MENU_LANGUAGE: u8 = 0x32;
    pub const USER_CONTROL_PRESSED: u8 = 0x44;
    pub const USER_CONTROL_RELEASED: u8 = 0x45;
    pub const GIVE_OSD_NAME: u8 = 0x46;
    pub const SET_OSD_NAME: u8 = 0x47;
    pub const SYSTEM_AUDIO_MODE_REQUEST: u8 = 0x70;
    pub const GIVE_AUDIO_STATUS: u8 = 0x71;
    pub const SET_SYSTEM_AUDIO_MODE: u8 = 0x72;
    pub const REPORT_AUDIO_STATUS: u8 = 0x7A;
    pub const GIVE_SYSTEM_AUDIO_MODE_STATUS: u8 = 0x7D;
    pub const SYSTEM_AUDIO_MODE_STATUS: u8 = 0x7E;
    pub const ROUTING_CHANGE: u8 = 0x80;
    pub const ROUTING_INFORMATION: u8 = 0x81;
    pub const ACTIVE_SOURCE: u8 = 0x82;
    pub const GIVE_PHYSICAL_ADDRESS: u8 = 0x83;
    pub const REPORT_PHYSICAL_ADDRESS: u8 = 0x84;
    pub const REQUEST_ACTIVE_SOURCE: u8 = 0x85;
    pub const SET_STREAM_PATH: u8 = 0x86;
    pub const DEVICE_VENDOR_ID: u8 = 0x87;
    pub const VENDOR_COMMAND: u8 = 0x89;
    pub const GIVE_DEVICE_VENDOR_ID: u8 = 0x8C;
    pub const MENU_REQUEST: u8 = 0x8D;
    pub const GIVE_DEVICE_POWER_STATUS: u8 = 0x8F;
    pub const REPORT_POWER_STATUS: u8 = 0x90;
    pub const GET_MENU_LANGUAGE: u8 = 0x91;
    pub const INACTIVE_SOURCE: u8 = 0x9D;
    pub const CEC_VERSION: u8 = 0x9E;
    pub const GET_CEC_VERSION: u8 = 0x9F;
    pub const VENDOR_COMMAND_WITH_ID: u8 = 0xA0;
    pub const REPORT_SHORT_AUDIO_DESCRIPTOR: u8 = 0xA3;
    pub const REQUEST_SHORT_AUDIO_DESCRIPTOR: u8 = 0xA4;
    pub const INITIATE_ARC: u8 = 0xC0;
    pub const REPORT_ARC_INITIATED: u8 = 0xC1;
    pub const REPORT_ARC_TERMINATED: u8 = 0xC2;
    pub const REQUEST_ARC_INITIATION: u8 = 0xC3;
    pub const REQUEST_ARC_TERMINATION: u8 = 0xC4;
    pub const TERMINATE_ARC: u8 = 0xC5;
    pub const ABORT: u8 = 0xFF;
}

/// Remote control key codes for [`op::USER_CONTROL_PRESSED`], by the names the API uses.
pub const KEYS: [(&str, u8); 12] = [
    ("volume_up", 0x41),
    ("volume_down", 0x42),
    ("mute_toggle", 0x43),
    ("mute_on", 0x65),
    ("mute_off", 0x66),
    ("power_on", 0x6D),
    ("power_off", 0x6C),
    ("play", 0x44),
    ("stop", 0x45),
    ("pause", 0x46),
    ("next", 0x4B),
    ("previous", 0x4C),
];

pub fn key_code(name: &str) -> Option<u8> {
    KEYS.iter().find(|k| k.0 == name).map(|k| k.1)
}

/// Messages that ask something of us, so they are never the answer to what we sent.
pub fn is_question(o: u8) -> bool {
    use op::*;
    matches!(
        o,
        GIVE_OSD_NAME
            | GIVE_AUDIO_STATUS
            | GIVE_SYSTEM_AUDIO_MODE_STATUS
            | GIVE_PHYSICAL_ADDRESS
            | GIVE_DEVICE_VENDOR_ID
            | GIVE_DEVICE_POWER_STATUS
            | GET_MENU_LANGUAGE
            | GET_CEC_VERSION
            | REQUEST_ACTIVE_SOURCE
    )
}

pub fn op_name(o: u8) -> &'static str {
    use op::*;
    match o {
        FEATURE_ABORT => "Feature Abort",
        IMAGE_VIEW_ON => "Image View On",
        TEXT_VIEW_ON => "Text View On",
        STANDBY => "Standby",
        SET_MENU_LANGUAGE => "Set Menu Language",
        USER_CONTROL_PRESSED => "User Control Pressed",
        USER_CONTROL_RELEASED => "User Control Released",
        GIVE_OSD_NAME => "Give OSD Name",
        SET_OSD_NAME => "Set OSD Name",
        SYSTEM_AUDIO_MODE_REQUEST => "System Audio Mode Request",
        GIVE_AUDIO_STATUS => "Give Audio Status",
        SET_SYSTEM_AUDIO_MODE => "Set System Audio Mode",
        REPORT_AUDIO_STATUS => "Report Audio Status",
        GIVE_SYSTEM_AUDIO_MODE_STATUS => "Give System Audio Mode Status",
        SYSTEM_AUDIO_MODE_STATUS => "System Audio Mode Status",
        ROUTING_CHANGE => "Routing Change",
        ROUTING_INFORMATION => "Routing Information",
        ACTIVE_SOURCE => "Active Source",
        GIVE_PHYSICAL_ADDRESS => "Give Physical Address",
        REPORT_PHYSICAL_ADDRESS => "Report Physical Address",
        REQUEST_ACTIVE_SOURCE => "Request Active Source",
        SET_STREAM_PATH => "Set Stream Path",
        DEVICE_VENDOR_ID => "Device Vendor ID",
        VENDOR_COMMAND => "Vendor Command",
        GIVE_DEVICE_VENDOR_ID => "Give Device Vendor ID",
        MENU_REQUEST => "Menu Request",
        GIVE_DEVICE_POWER_STATUS => "Give Device Power Status",
        REPORT_POWER_STATUS => "Report Power Status",
        GET_MENU_LANGUAGE => "Get Menu Language",
        INACTIVE_SOURCE => "Inactive Source",
        CEC_VERSION => "CEC Version",
        GET_CEC_VERSION => "Get CEC Version",
        VENDOR_COMMAND_WITH_ID => "Vendor Command With ID",
        REPORT_SHORT_AUDIO_DESCRIPTOR => "Report Short Audio Descriptor",
        REQUEST_SHORT_AUDIO_DESCRIPTOR => "Request Short Audio Descriptor",
        INITIATE_ARC => "Initiate ARC",
        REPORT_ARC_INITIATED => "Report ARC Initiated",
        REPORT_ARC_TERMINATED => "Report ARC Terminated",
        REQUEST_ARC_INITIATION => "Request ARC Initiation",
        REQUEST_ARC_TERMINATION => "Request ARC Termination",
        TERMINATE_ARC => "Terminate ARC",
        ABORT => "Abort",
        _ => "?",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Msg {
    pub len: usize,
    pub data: [u8; MAX_LEN],
}

impl Msg {
    pub fn new(from: u8, to: u8, bytes: &[u8]) -> Self {
        let mut data = [0u8; MAX_LEN];
        data[0] = from << 4 | (to & 15);
        data[1..1 + bytes.len()].copy_from_slice(bytes);
        Self { len: 1 + bytes.len(), data }
    }
    pub fn from_bytes(b: &[u8]) -> Self {
        let mut data = [0u8; MAX_LEN];
        let n = b.len().min(MAX_LEN);
        data[..n].copy_from_slice(&b[..n]);
        Self { len: n, data }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
    pub fn from(&self) -> u8 {
        self.data[0] >> 4
    }
    pub fn to(&self) -> u8 {
        self.data[0] & 15
    }
    pub fn is_broadcast(&self) -> bool {
        self.to() == BROADCAST
    }
    pub fn opcode(&self) -> Option<u8> {
        (self.len > 1).then(|| self.data[1])
    }
    pub fn args(&self) -> &[u8] {
        if self.len > 2 {
            &self.data[2..self.len]
        } else {
            &[]
        }
    }

    /// "50:84 10 00 05  Report Physical Address"
    pub fn describe(&self, out: &mut impl Write) -> core::fmt::Result {
        for (i, b) in self.bytes().iter().enumerate() {
            if i == 1 {
                out.write_char(':')?;
            } else if i > 1 {
                out.write_char(' ')?;
            }
            write!(out, "{:02X}", b)?;
        }
        match self.opcode() {
            Some(o) => write!(out, "  {}", op_name(o)),
            None => out.write_str("  (poll)"),
        }
    }
}

/// Result of sending a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TxResult {
    /// Directed: the follower acknowledged. Broadcast: nobody rejected it.
    Ack,
    /// Directed: nobody acknowledged.
    Nack,
    /// Lost arbitration or the line was stuck, after retries.
    Failed,
}

/// What the TV logic wants done.
#[derive(Default)]
pub struct Actions {
    pub send: [Option<Msg>; 4],
    n: usize,
}

impl Actions {
    fn push(&mut self, m: Msg) {
        if self.n < self.send.len() {
            self.send[self.n] = Some(m);
            self.n += 1;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Msg> {
        self.send.iter().flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArcState {
    Off,
    /// We asked for ARC and wait for Initiate ARC.
    Requested,
    On,
}

/// Times are in milliseconds from any fixed start.
pub struct Tv {
    pub osd_name: &'static [u8],
    pub amp_pa: Option<u16>,
    pub arc: ArcState,
    pub system_audio: bool,
    /// The amp's last Report Audio Status: bit 7 mute, bits 0-6 volume.
    pub audio_status: Option<u8>,
    /// The amp refused Give Audio Status, so don't ask again.
    no_audio_status: bool,
    /// Whether to keep asking for ARC. Turned off by a Terminate ARC request from the parent.
    pub want_arc: bool,
    started: bool,
    next_try_ms: u64,
    tries: u32,
}

/// Delay before the first request after hot plug, giving the amp time to read the EDID.
pub const START_DELAY_MS: u64 = 1500;
pub const RETRY_MS: u64 = 5000;
/// Ask for the volume every this many retry times (30 s).
const AUDIO_STATUS_TRIES: u32 = 6;

impl Tv {
    pub const fn new(osd_name: &'static [u8]) -> Self {
        Self {
            osd_name,
            amp_pa: None,
            arc: ArcState::Off,
            system_audio: false,
            audio_status: None,
            no_audio_status: false,
            want_arc: true,
            started: false,
            next_try_ms: 0,
            tries: 0,
        }
    }

    /// Hot plug went up (amp connected and seeing a TV).
    pub fn start(&mut self, now_ms: u64) {
        *self = Self { osd_name: self.osd_name, want_arc: self.want_arc, ..Self::new(self.osd_name) };
        self.started = true;
        self.next_try_ms = now_ms + START_DELAY_MS;
    }

    /// Hot plug went down or the amp lost its 5 V.
    pub fn stop(&mut self) {
        self.started = false;
        self.arc = ArcState::Off;
        self.system_audio = false;
        self.audio_status = None;
        self.amp_pa = None;
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    /// Ask for ARC now (from the parent or a key press).
    pub fn request_arc(&mut self, now_ms: u64) {
        self.want_arc = true;
        self.next_try_ms = now_ms;
    }

    pub fn terminate_arc(&mut self) -> Actions {
        self.want_arc = false;
        let mut a = Actions::default();
        if self.arc != ArcState::Off {
            a.push(Msg::new(TV, AUDIO_SYSTEM, &[op::REQUEST_ARC_TERMINATION]));
        }
        a
    }

    pub fn tick(&mut self, now_ms: u64) -> Actions {
        let mut a = Actions::default();
        if !self.started || now_ms < self.next_try_ms {
            return a;
        }
        if self.tries == 0 {
            // Announce ourselves once per start.
            a.push(Msg::new(TV, BROADCAST, &[op::REPORT_PHYSICAL_ADDRESS, 0x00, 0x00, 0x00]));
            a.push(Msg::new(TV, AUDIO_SYSTEM, &[op::GIVE_PHYSICAL_ADDRESS]));
        }
        if self.want_arc && self.arc != ArcState::On {
            if !self.system_audio {
                a.push(Msg::new(TV, AUDIO_SYSTEM, &[op::SYSTEM_AUDIO_MODE_REQUEST, 0x00, 0x00]));
            }
            a.push(Msg::new(TV, AUDIO_SYSTEM, &[op::REQUEST_ARC_INITIATION]));
            self.arc = ArcState::Requested;
        }
        // The amp should report changes by itself; ask now and then in case it doesn't.
        if self.arc == ArcState::On && !self.no_audio_status && (self.audio_status.is_none() || self.tries % AUDIO_STATUS_TRIES == 0) {
            a.push(Msg::new(TV, AUDIO_SYSTEM, &[op::GIVE_AUDIO_STATUS]));
        }
        self.tries += 1;
        self.next_try_ms = now_ms + RETRY_MS;
        a
    }

    pub fn on_message(&mut self, m: &Msg, now_ms: u64) -> Actions {
        let mut a = Actions::default();
        let Some(o) = m.opcode() else { return a };
        let to_us = m.to() == TV;
        if !to_us && !m.is_broadcast() {
            return a;
        }
        let from = m.from();
        let reply = |bytes: &[u8]| Msg::new(TV, from, bytes);
        let bcast = |bytes: &[u8]| Msg::new(TV, BROADCAST, bytes);
        match o {
            op::GIVE_PHYSICAL_ADDRESS if to_us => {
                a.push(bcast(&[op::REPORT_PHYSICAL_ADDRESS, 0x00, 0x00, 0x00]))
            }
            op::GIVE_DEVICE_VENDOR_ID if to_us => {
                a.push(bcast(&[op::DEVICE_VENDOR_ID, 0x00, 0x00, 0x00]))
            }
            op::GIVE_DEVICE_POWER_STATUS if to_us => a.push(reply(&[op::REPORT_POWER_STATUS, 0x00])),
            op::GET_CEC_VERSION if to_us => a.push(reply(&[op::CEC_VERSION, 0x05])),
            op::GIVE_OSD_NAME if to_us => {
                let mut b = [0u8; 15];
                b[0] = op::SET_OSD_NAME;
                let n = self.osd_name.len().min(14);
                b[1..1 + n].copy_from_slice(&self.osd_name[..n]);
                a.push(reply(&b[..1 + n]))
            }
            op::GET_MENU_LANGUAGE if to_us => a.push(bcast(&[op::SET_MENU_LANGUAGE, b'e', b'n', b'g'])),
            op::REQUEST_ACTIVE_SOURCE => a.push(bcast(&[op::ACTIVE_SOURCE, 0x00, 0x00])),
            op::REPORT_PHYSICAL_ADDRESS => {
                if let [hi, lo, ..] = *m.args() {
                    if from == AUDIO_SYSTEM {
                        self.amp_pa = Some(u16::from_be_bytes([hi, lo]));
                        // The amp has just appeared: ask for ARC soon if we still need it.
                        if self.want_arc && self.arc != ArcState::On && self.started {
                            self.next_try_ms = self.next_try_ms.min(now_ms + 200);
                        }
                    }
                }
            }
            op::INITIATE_ARC if to_us => {
                if self.want_arc {
                    self.arc = ArcState::On;
                    a.push(reply(&[op::REPORT_ARC_INITIATED]));
                } else {
                    a.push(reply(&[op::REPORT_ARC_TERMINATED]));
                }
            }
            op::TERMINATE_ARC if to_us => {
                self.arc = ArcState::Off;
                a.push(reply(&[op::REPORT_ARC_TERMINATED]));
            }
            op::SET_SYSTEM_AUDIO_MODE | op::SYSTEM_AUDIO_MODE_STATUS => {
                if let Some(&on) = m.args().first() {
                    self.system_audio = on == 1;
                }
            }
            op::FEATURE_ABORT => {
                // The amp refused something. If it was our ARC request, try again later.
                if m.args().first() == Some(&op::REQUEST_ARC_INITIATION) && self.arc == ArcState::Requested {
                    self.arc = ArcState::Off;
                }
                if m.args().first() == Some(&op::GIVE_AUDIO_STATUS) {
                    self.no_audio_status = true;
                }
            }
            op::REPORT_AUDIO_STATUS if from == AUDIO_SYSTEM => {
                if let Some(&s) = m.args().first() {
                    self.audio_status = Some(s);
                }
            }
            // Things a TV hears and needs no answer for.
            op::REPORT_AUDIO_STATUS
            | op::REPORT_POWER_STATUS
            | op::SET_OSD_NAME
            | op::DEVICE_VENDOR_ID
            | op::CEC_VERSION
            | op::ACTIVE_SOURCE
            | op::INACTIVE_SOURCE
            | op::ROUTING_CHANGE
            | op::ROUTING_INFORMATION
            | op::SET_STREAM_PATH
            | op::STANDBY
            | op::IMAGE_VIEW_ON
            | op::TEXT_VIEW_ON
            | op::REPORT_SHORT_AUDIO_DESCRIPTOR
            | op::USER_CONTROL_RELEASED
            | op::REPORT_ARC_INITIATED
            | op::REPORT_ARC_TERMINATED
            | op::VENDOR_COMMAND
            | op::VENDOR_COMMAND_WITH_ID => {}
            _ if to_us => {
                // Directed message we don't handle: refuse it, as the standard asks.
                a.push(reply(&[op::FEATURE_ABORT, o, 0x00]));
            }
            _ => {}
        }
        a
    }

    /// A message we sent was not acknowledged.
    pub fn on_tx_result(&mut self, m: &Msg, r: TxResult) {
        if r != TxResult::Ack && m.opcode() == Some(op::REQUEST_ARC_INITIATION) && self.arc == ArcState::Requested {
            self.arc = ArcState::Off;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(a: &Actions) -> Vec<Vec<u8>> {
        a.iter().map(|m| m.bytes().to_vec()).collect()
    }

    #[test]
    fn arc_handshake() {
        let mut tv = Tv::new(b"EAV ARC");
        tv.start(0);
        assert!(sent(&tv.tick(100)).is_empty());
        let a = sent(&tv.tick(START_DELAY_MS));
        assert!(a.contains(&vec![0x0F, 0x84, 0, 0, 0]));
        assert!(a.contains(&vec![0x05, 0xC3]));
        assert_eq!(tv.arc, ArcState::Requested);
        // Amp says hello and starts ARC.
        tv.on_message(&Msg::from_bytes(&[0x5F, 0x84, 0x10, 0x00, 0x05]), 2000);
        assert_eq!(tv.amp_pa, Some(0x1000));
        let a = sent(&tv.on_message(&Msg::from_bytes(&[0x50, 0xC0]), 2100));
        assert_eq!(a, vec![vec![0x05, 0xC1]]);
        assert_eq!(tv.arc, ArcState::On);
        tv.on_message(&Msg::from_bytes(&[0x5F, 0x72, 0x01]), 2200);
        assert!(tv.system_audio);
        // No more requests once ARC is on.
        let a = sent(&tv.tick(10_000));
        assert!(!a.contains(&vec![0x05, 0xC3]));
    }

    #[test]
    fn volume() {
        let mut tv = Tv::new(b"X");
        tv.start(0);
        tv.tick(START_DELAY_MS);
        tv.on_message(&Msg::from_bytes(&[0x50, 0xC0]), 2000);
        assert_eq!(sent(&tv.tick(10_000)), vec![vec![0x05, 0x71]]);
        tv.on_message(&Msg::from_bytes(&[0x50, 0x7A, 0x99]), 10_100);
        assert_eq!(tv.audio_status, Some(0x99));
        // Known now: asked again only now and then.
        let asked = (1..=12).filter(|i| !sent(&tv.tick(10_000 + i * RETRY_MS)).is_empty()).count();
        assert_eq!(asked, 2);
        // An amp that refuses the question is left alone.
        tv.on_message(&Msg::from_bytes(&[0x50, 0x00, 0x71, 0x00]), 0);
        assert!((1..=12).all(|i| sent(&tv.tick(100_000 + i * RETRY_MS)).is_empty()));
        tv.stop();
        assert_eq!(tv.audio_status, None);
        assert_eq!(key_code("volume_up"), Some(0x41));
        assert_eq!(key_code("nonsense"), None);
    }

    #[test]
    fn retries_after_nack() {
        let mut tv = Tv::new(b"X");
        tv.start(0);
        let a = tv.tick(START_DELAY_MS);
        for m in a.iter() {
            tv.on_tx_result(m, TxResult::Nack);
        }
        assert_eq!(tv.arc, ArcState::Off);
        assert!(sent(&tv.tick(START_DELAY_MS + 100)).is_empty());
        assert!(sent(&tv.tick(START_DELAY_MS + RETRY_MS)).contains(&vec![0x05, 0xC3]));
    }

    #[test]
    fn answers_and_aborts() {
        let mut tv = Tv::new(b"EAV ARC");
        tv.start(0);
        assert_eq!(sent(&tv.on_message(&Msg::from_bytes(&[0x50, 0x8F]), 0)), vec![vec![0x05, 0x90, 0x00]]);
        assert_eq!(sent(&tv.on_message(&Msg::from_bytes(&[0x50, 0x46]), 0))[0][..3], [0x05, 0x47, b'E']);
        // Unknown directed opcode gets a Feature Abort, broadcast gets nothing.
        assert_eq!(sent(&tv.on_message(&Msg::from_bytes(&[0x50, 0x12]), 0)), vec![vec![0x05, 0x00, 0x12, 0x00]]);
        assert!(sent(&tv.on_message(&Msg::from_bytes(&[0x5F, 0x12]), 0)).is_empty());
        // Messages for other devices are ignored.
        assert!(sent(&tv.on_message(&Msg::from_bytes(&[0x54, 0x8F]), 0)).is_empty());
        // Feature Abort never gets a Feature Abort back.
        assert!(sent(&tv.on_message(&Msg::from_bytes(&[0x50, 0x00, 0x70, 0x00]), 0)).is_empty());
    }

    #[test]
    fn describe() {
        let mut s = String::new();
        Msg::from_bytes(&[0x5F, 0x84, 0x10, 0x00, 0x05]).describe(&mut s).unwrap();
        assert_eq!(s, "5F:84 10 00 05  Report Physical Address");
    }
}
