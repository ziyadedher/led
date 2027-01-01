//! Wi-Fi provisioning without reflashing.
//!
//! Two front ends feed the same [`Credentials`]:
//!
//! * **SoftAP portal**: with no stored credentials (or after an 8 s
//!   knob press) the panel opens an open AP `LED-Setup-XXXX` and shows
//!   the SSID and portal address on the matrix (display-core's setup
//!   scene). The form at `http://192.168.71.1/` posts
//!   `ssid`, `password` and optionally `panel` (the panel name).
//! * **Improv Serial** (<https://www.improv-wifi.com/serial/>) over the
//!   USB console, so a browser (ESP Web Tools, or later the dash via Web
//!   Serial) can provision right after flashing.

/// Validated station credentials (+ optional panel name override).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credentials {
    pub ssid: String,
    pub password: String,
    pub panel: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CredError {
    SsidLength,
    PasswordLength,
    PanelName,
}

impl Credentials {
    /// SSID 1..=32 bytes; password empty (open network) or 8..=63
    /// (WPA2 passphrase) or 64 hex digits (raw PSK); panel name 1..=64
    /// printable characters.
    pub fn new(ssid: &str, password: &str, panel: Option<&str>) -> Result<Self, CredError> {
        if ssid.is_empty() || ssid.len() > 32 {
            return Err(CredError::SsidLength);
        }
        let plen = password.len();
        let psk = plen == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
        if !(plen == 0 || (8..=63).contains(&plen) || psk) {
            return Err(CredError::PasswordLength);
        }
        let panel = panel.map(str::trim).filter(|p| !p.is_empty());
        if let Some(p) = panel {
            if p.len() > 64 || p.chars().any(char::is_control) {
                return Err(CredError::PanelName);
            }
        }
        Ok(Self {
            ssid: ssid.to_string(),
            password: password.to_string(),
            panel: panel.map(str::to_string),
        })
    }
}

/// Decode `application/x-www-form-urlencoded`.
#[must_use]
pub fn parse_form(body: &str) -> Vec<(String, String)> {
    body.split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (url_decode(k), url_decode(v))
        })
        .collect()
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push(h << 4 | l);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Credentials from the portal form.
pub fn credentials_from_form(body: &str) -> Result<Credentials, CredError> {
    let form = parse_form(body);
    let get = |k: &str| form.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
    // The dropdown's "Other" entry is empty: the name is typed instead.
    let ssid = get("ssid").filter(|s| !s.is_empty()).or_else(|| get("ssid_other"));
    Credentials::new(ssid.unwrap_or(""), get("password").unwrap_or(""), get("panel"))
}

/// AP SSID from the station MAC's last two bytes.
#[must_use]
pub fn ap_ssid(mac: [u8; 6]) -> String {
    format!("LED-Setup-{:02X}{:02X}", mac[4], mac[5])
}

/// Answer a DNS query with `ip`, whatever the name. A phone joining the
/// setup network looks up its connectivity-check host; pointing that at
/// the portal is what makes the setup page open by itself.
///
/// Non-A queries (AAAA, HTTPS) get an empty answer so clients fall back
/// to A at once. `None` for anything that isn't a plain query.
#[must_use]
pub fn dns_reply(query: &[u8], ip: [u8; 4]) -> Option<Vec<u8>> {
    let header = query.get(..12)?;
    // QR (response) or a non-zero opcode, or no question: ignore.
    if header[2] & 0xf8 != 0 || u16::from_be_bytes([header[4], header[5]]) == 0 {
        return None;
    }
    // First question: labels up to the root, then type and class.
    let mut end = 12;
    loop {
        let len = usize::from(*query.get(end)?);
        end += 1;
        if len == 0 {
            break;
        }
        if len > 63 {
            return None; // compression pointers aren't valid here
        }
        end += len;
    }
    let question = query.get(12..end + 4)?;
    let is_a = query[end..end + 4] == [0, 1, 0, 1];

    let mut out = Vec::with_capacity(12 + question.len() + 16);
    out.extend_from_slice(&header[..2]);
    // Response, authoritative, recursion desired copied, no error.
    out.extend_from_slice(&[0x84 | (header[2] & 1), 0x80]);
    out.extend_from_slice(&[0, 1, 0, u8::from(is_a), 0, 0, 0, 0]);
    out.extend_from_slice(question);
    if is_a {
        // Name = pointer to the question, A, IN, TTL 10 s, 4 bytes.
        out.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 10, 0, 4]);
        out.extend_from_slice(&ip);
    }
    Some(out)
}

/// Whether a disconnect reason means the network refused the password:
/// MIC failure, 4-way handshake timeout, 802.1X / auth / handshake fail.
#[must_use]
pub fn password_rejected(reason: u16) -> bool {
    matches!(reason, 14 | 15 | 23 | 202 | 204)
}

/// The line under the setup QR code: what went wrong, then what to do.
#[must_use]
pub fn setup_note(ap: &str, portal: &str, ssid: &str, reason: u16) -> String {
    let problem = match reason {
        0 => String::new(),
        r if password_rejected(r) => format!("Wrong password for {ssid}. "),
        201 | 210..=212 => format!("Can't find {ssid}. "),
        _ => format!("Can't join {ssid}. "),
    };
    format!("{problem}Scan to set up Wi-Fi, or join {ap} and open {portal}")
}

/// What to tell the person at the portal after a failed join, from the
/// 802.11 / ESP-IDF disconnect reason code.
#[must_use]
pub fn join_failure(ssid: &str, reason: u16) -> Option<String> {
    Some(match reason {
        0 => return None,
        r if password_rejected(r) => format!("{ssid} rejected the password. Check it and try again."),
        // No AP found (201, and 210-212: security or signal mismatch).
        201 | 210..=212 => format!("Couldn't find {ssid}. It has to be a 2.4 GHz network in range."),
        r => format!("Couldn't join {ssid} (code {r}). Try again."),
    })
}

/// Shown once credentials are stored and the panel is restarting.
#[must_use]
pub fn saved_page(ssid: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\"><title>LED panel setup</title>\
<style>body{{font:16px system-ui,sans-serif;max-width:26em;margin:2em auto;padding:0 1em;background:#111;color:#eee}}</style>\
</head><body><h1>Saved</h1><p>The panel is restarting to join {}. If it shows Wi-Fi setup again after a minute, \
rejoin its network to see what went wrong.</p></body></html>",
        html_escape(ssid)
    )
}

/// Minimal HTML escaping for values echoed into the portal page.
#[must_use]
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The portal page. `networks` is a scan result (SSIDs, strongest
/// first); `message` an optional status line.
#[must_use]
pub fn portal_page(networks: &[String], ssid: &str, panel: &str, message: Option<&str>) -> String {
    // A network that failed or went out of range stays selected.
    let missing = Some(ssid.to_string()).filter(|s| !s.is_empty() && !networks.contains(s));
    let options: String = networks
        .iter()
        .chain(&missing)
        .map(|n| {
            let sel = if n == ssid { " selected" } else { "" };
            format!("<option value=\"{0}\"{sel}>{0}</option>", html_escape(n))
        })
        .collect();
    let msg = message.map(|m| format!("<p class=m>{}</p>", html_escape(m))).unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\"><title>LED panel setup</title>\
<style>body{{font:16px system-ui,sans-serif;max-width:26em;margin:2em auto;padding:0 1em;background:#111;color:#eee}}\
label{{display:block;margin:1em 0 .3em}}input,select{{width:100%;padding:.5em;box-sizing:border-box;font:inherit}}\
.c{{display:flex;gap:.5em;align-items:center}}.c input{{width:auto}}\
button{{margin-top:1.5em;padding:.6em 1.2em;font:inherit;background:#ff8a2c;border:0;color:#111}}\
.m{{color:#ff8a2c}}</style></head><body><h1>LED panel</h1>{msg}\
<form method=post action=/save>\
<label for=s>Wi-Fi network</label><select id=s name=ssid>{options}<option value=\"\">Other network</option></select>\
<div id=d><label for=o>Network name</label>\
<input id=o name=ssid_other maxlength=32 autocomplete=off autocapitalize=none autocorrect=off></div>\
<label for=p>Password</label><input id=p name=password type=password maxlength=64 autocapitalize=none autocorrect=off>\
<label class=c><input type=checkbox id=v>Show password</label>\
<label for=q>Panel name</label><input id=q name=panel value=\"{panel}\" maxlength=64>\
<button>Connect</button></form>\
<script>var $=function(i){{return document.getElementById(i)}};\
function u(){{$('d').hidden=$('s').value!==''}}$('s').onchange=u;u();\
$('v').onchange=function(){{$('p').type=this.checked?'text':'password'}}</script></body></html>",
        panel = html_escape(panel),
    )
}

// ---------------------------------------------------------------------
// Improv Serial
// ---------------------------------------------------------------------

pub mod improv {
    //! Improv Serial v1 framing: `"IMPROV" | version | type | len |
    //! data | checksum`, checksum = sum of all preceding bytes mod 256.

    pub const HEADER: &[u8; 6] = b"IMPROV";
    pub const VERSION: u8 = 1;

    pub const TYPE_CURRENT_STATE: u8 = 0x01;
    pub const TYPE_ERROR_STATE: u8 = 0x02;
    pub const TYPE_RPC: u8 = 0x03;
    pub const TYPE_RPC_RESULT: u8 = 0x04;

    pub const STATE_READY: u8 = 0x02;
    pub const STATE_PROVISIONING: u8 = 0x03;
    pub const STATE_PROVISIONED: u8 = 0x04;

    pub const ERROR_NONE: u8 = 0x00;
    pub const ERROR_INVALID_RPC: u8 = 0x01;
    pub const ERROR_UNKNOWN_RPC: u8 = 0x02;
    pub const ERROR_UNABLE_TO_CONNECT: u8 = 0x03;

    pub const CMD_WIFI_SETTINGS: u8 = 0x01;
    pub const CMD_GET_STATE: u8 = 0x02;
    pub const CMD_GET_INFO: u8 = 0x03;
    pub const CMD_SCAN: u8 = 0x04;

    /// A decoded RPC from the client.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Rpc {
        WifiSettings { ssid: String, password: String },
        GetState,
        GetInfo,
        Scan,
        Unknown(u8),
    }

    /// Build one packet.
    #[must_use]
    pub fn packet(kind: u8, data: &[u8]) -> Vec<u8> {
        let len = u8::try_from(data.len()).unwrap_or(u8::MAX);
        let mut p = Vec::with_capacity(10 + data.len());
        p.extend_from_slice(HEADER);
        p.push(VERSION);
        p.push(kind);
        p.push(len);
        p.extend_from_slice(&data[..usize::from(len)]);
        let sum = p.iter().fold(0u8, |a, &b| a.wrapping_add(b));
        p.push(sum);
        p.push(b'\n');
        p
    }

    #[must_use]
    pub fn current_state(state: u8) -> Vec<u8> {
        packet(TYPE_CURRENT_STATE, &[state])
    }

    #[must_use]
    pub fn error_state(err: u8) -> Vec<u8> {
        packet(TYPE_ERROR_STATE, &[err])
    }

    /// RPC result: `cmd | total_len | (len | bytes)*`.
    #[must_use]
    pub fn rpc_result(cmd: u8, strings: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        for s in strings {
            let b = s.as_bytes();
            let n = b.len().min(255);
            body.push(n as u8);
            body.extend_from_slice(&b[..n]);
        }
        let mut data = vec![cmd, u8::try_from(body.len()).unwrap_or(u8::MAX)];
        data.extend_from_slice(&body);
        packet(TYPE_RPC_RESULT, &data)
    }

    fn decode_rpc(data: &[u8]) -> Option<Rpc> {
        let (&cmd, rest) = data.split_first()?;
        let (&len, payload) = rest.split_first()?;
        let payload = payload.get(..usize::from(len))?;
        Some(match cmd {
            CMD_WIFI_SETTINGS => {
                let (&sl, rest) = payload.split_first()?;
                let ssid = rest.get(..usize::from(sl))?;
                let rest = &rest[usize::from(sl)..];
                let (&pl, rest) = rest.split_first()?;
                let pass = rest.get(..usize::from(pl))?;
                Rpc::WifiSettings {
                    ssid: String::from_utf8(ssid.to_vec()).ok()?,
                    password: String::from_utf8(pass.to_vec()).ok()?,
                }
            }
            CMD_GET_STATE => Rpc::GetState,
            CMD_GET_INFO => Rpc::GetInfo,
            CMD_SCAN => Rpc::Scan,
            other => Rpc::Unknown(other),
        })
    }

    /// What the parser found.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Parsed {
        Rpc(Rpc),
        /// Framed packet with a bad checksum or malformed RPC body.
        Invalid,
    }

    /// Byte-stream parser; tolerates log noise and partial packets.
    #[derive(Default)]
    pub struct Parser {
        buf: Vec<u8>,
    }

    impl Parser {
        /// Feed bytes; returns every complete packet found.
        pub fn feed(&mut self, bytes: &[u8]) -> Vec<Parsed> {
            self.buf.extend_from_slice(bytes);
            let mut out = Vec::new();
            loop {
                // Drop everything before the next header candidate.
                match find(&self.buf, HEADER) {
                    Some(0) => {}
                    Some(i) => {
                        self.buf.drain(..i);
                    }
                    None => {
                        // Keep a possible partial header at the tail.
                        let keep = (1..HEADER.len())
                            .rev()
                            .find(|&k| self.buf.ends_with(&HEADER[..k]))
                            .unwrap_or(0);
                        let cut = self.buf.len() - keep;
                        self.buf.drain(..cut);
                        return out;
                    }
                }
                // Reject a false header (e.g. "IMPROV" in a log line)
                // as early as possible so it can't swallow a real packet.
                if self.buf.len() >= 7 && self.buf[6] != VERSION {
                    self.buf.drain(..1);
                    continue;
                }
                if self.buf.len() >= 8
                    && !(TYPE_CURRENT_STATE..=TYPE_RPC_RESULT).contains(&self.buf[7])
                {
                    self.buf.drain(..1);
                    continue;
                }
                if self.buf.len() < 9 {
                    return out;
                }
                let len = usize::from(self.buf[8]);
                let total = 9 + len + 1;
                if self.buf.len() < total {
                    return out;
                }
                let packet: Vec<u8> = self.buf.drain(..total).collect();
                let sum = packet[..total - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
                if sum != packet[total - 1] {
                    out.push(Parsed::Invalid);
                    continue;
                }
                if packet[7] != TYPE_RPC {
                    continue;
                }
                out.push(decode_rpc(&packet[9..9 + len]).map_or(Parsed::Invalid, Parsed::Rpc));
            }
        }
    }

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }
}

#[cfg(test)]
mod tests {
    use super::improv::*;
    use super::*;
    use proptest::prelude::*;

    fn dns_query(qtype: u8) -> Vec<u8> {
        let mut q = vec![0xab, 0xcd, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for label in ["captive", "apple", "com"] {
            q.push(label.len() as u8);
            q.extend_from_slice(label.as_bytes());
        }
        q.extend_from_slice(&[0, 0, qtype, 0, 1]);
        q
    }

    #[test]
    fn join_failures_say_what_to_fix() {
        assert_eq!(join_failure("home", 0), None);
        assert!(join_failure("home", 15).unwrap().contains("password"));
        assert!(join_failure("home", 201).unwrap().contains("2.4 GHz"));
        assert_eq!(setup_note("AP", "1.2.3.4", "", 0), "Scan to set up Wi-Fi, or join AP and open 1.2.3.4");
        assert!(setup_note("AP", "1.2.3.4", "home", 15).starts_with("Wrong password for home. Scan"));
        assert!(join_failure("home", 8).unwrap().contains("code 8"));
    }

    #[test]
    fn dns_points_every_name_at_the_portal() {
        let q = dns_query(1);
        let r = dns_reply(&q, [192, 168, 71, 1]).unwrap();
        assert_eq!(&r[..2], &q[..2]);
        assert_eq!(&r[2..12], &[0x85, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
        assert_eq!(&r[12..q.len()], &q[12..]);
        assert_eq!(&r[r.len() - 6..], &[0, 4, 192, 168, 71, 1]);
        // AAAA: no error, no answers.
        let r = dns_reply(&dns_query(28), [192, 168, 71, 1]).unwrap();
        assert_eq!(r[3] & 0xf, 0);
        assert_eq!(&r[6..8], &[0, 0]);
        // Responses aren't answered (no loops), nor is a truncated query.
        let mut resp = q.clone();
        resp[2] |= 0x80;
        assert_eq!(dns_reply(&resp, [0; 4]), None);
        assert_eq!(dns_reply(&q[..q.len() - 1], [0; 4]), None);
    }

    #[test]
    fn credential_validation() {
        assert!(Credentials::new("home", "", None).is_ok());
        assert!(Credentials::new("home", "password1", Some("  desk ")).unwrap().panel.as_deref() == Some("desk"));
        assert_eq!(Credentials::new("", "password1", None), Err(CredError::SsidLength));
        assert_eq!(Credentials::new(&"x".repeat(33), "", None), Err(CredError::SsidLength));
        assert_eq!(Credentials::new("home", "short", None), Err(CredError::PasswordLength));
        assert!(Credentials::new("home", &"a".repeat(64), None).is_ok(), "64 hex = raw PSK");
        assert_eq!(Credentials::new("home", &"g".repeat(64), None), Err(CredError::PasswordLength));
        assert_eq!(Credentials::new("home", "", Some("a\nb")), Err(CredError::PanelName));
        assert_eq!(Credentials::new("home", "", Some("   ")).unwrap().panel, None);
    }

    #[test]
    fn portal_form_parsing() {
        let c = credentials_from_form("ssid=My+Home%21&password=p%40ss%20word&panel=office").unwrap();
        assert_eq!(c.ssid, "My Home!");
        assert_eq!(c.password, "p@ss word");
        assert_eq!(c.panel.as_deref(), Some("office"));
        // Broken escapes pass through rather than panic.
        assert_eq!(parse_form("a=%zz&b=%4"), vec![("a".into(), "%zz".into()), ("b".into(), "%4".into())]);
        assert_eq!(credentials_from_form("password=12345678"), Err(CredError::SsidLength));
        // UTF-8 SSIDs.
        assert_eq!(credentials_from_form("ssid=caf%C3%A9").unwrap().ssid, "café");
    }

    #[test]
    fn portal_page_escapes() {
        let page = portal_page(&["<b>x".into(), "home".into()], "home", "a\"b", Some("bad & worse"));
        assert!(page.contains("<option value=\"&lt;b&gt;x\">&lt;b&gt;x</option>"));
        assert!(page.contains("<option value=\"home\" selected>"));
        assert!(page.contains("a&quot;b"));
        assert!(page.contains("bad &amp; worse"));
        assert!(!page.contains("<b>x"));
        // The saved network stays selectable when the scan missed it.
        assert!(portal_page(&[], "attic", "", None).contains("<option value=\"attic\" selected>"));
        // "Other network": the typed name is used.
        let c = credentials_from_form("ssid=&ssid_other=hidden&password=12345678").unwrap();
        assert_eq!(c.ssid, "hidden");
        assert_eq!(ap_ssid([0, 1, 2, 3, 0xab, 0x0c]), "LED-Setup-AB0C");
    }

    fn wifi_rpc(ssid: &str, pass: &str) -> Vec<u8> {
        let mut payload = vec![ssid.len() as u8];
        payload.extend_from_slice(ssid.as_bytes());
        payload.push(pass.len() as u8);
        payload.extend_from_slice(pass.as_bytes());
        let mut data = vec![CMD_WIFI_SETTINGS, payload.len() as u8];
        data.extend(payload);
        packet(TYPE_RPC, &data)
    }

    #[test]
    fn improv_packet_bytes_match_spec_example() {
        // Current state "ready": IMPROV 01 01 01 02 <sum> \n
        let p = current_state(STATE_READY);
        assert_eq!(&p[..10], b"IMPROV\x01\x01\x01\x02");
        let sum = p[..10].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(p[10], sum);
        assert_eq!(p[11], b'\n');
        let r = rpc_result(CMD_WIFI_SETTINGS, &["https://x"]);
        assert_eq!(&r[9..12], &[CMD_WIFI_SETTINGS, 10, 9]);
    }

    #[test]
    fn improv_parser_survives_noise_and_splits() {
        let mut p = Parser::default();
        let mut stream = b"I (123) boot: log line IMPRO".to_vec();
        stream.extend(b"V garbage ");
        stream.extend(wifi_rpc("home", "hunter22"));
        stream.extend(b"more logs");
        let (a, b) = stream.split_at(31);
        let mut found = p.feed(a);
        found.extend(p.feed(b));
        assert_eq!(
            found,
            vec![Parsed::Rpc(Rpc::WifiSettings { ssid: "home".into(), password: "hunter22".into() })]
        );
        // Corrupt checksum.
        let mut bad = wifi_rpc("home", "hunter22");
        let n = bad.len();
        bad[n - 2] ^= 0xff;
        assert_eq!(p.feed(&bad), vec![Parsed::Invalid]);
        // Device-info RPC.
        assert_eq!(p.feed(&packet(TYPE_RPC, &[CMD_GET_INFO, 0])), vec![Parsed::Rpc(Rpc::GetInfo)]);
    }

    proptest! {
        /// Any credentials survive an encode -> byte-at-a-time parse.
        #[test]
        fn improv_round_trip(ssid in "[ -~]{1,32}", pass in "[ -~]{0,63}") {
            let mut p = Parser::default();
            let bytes = wifi_rpc(&ssid, &pass);
            let mut found = Vec::new();
            for b in bytes {
                found.extend(p.feed(&[b]));
            }
            prop_assert_eq!(found, vec![Parsed::Rpc(Rpc::WifiSettings { ssid, password: pass })]);
        }

        #[test]
        fn dns_reply_total(q in proptest::collection::vec(any::<u8>(), 0..80)) {
            let _ = dns_reply(&q, [1, 2, 3, 4]);
        }

        /// The parser never panics on arbitrary input.
        #[test]
        fn improv_parser_total(noise in proptest::collection::vec(any::<u8>(), 0..512)) {
            let mut p = Parser::default();
            let _ = p.feed(&noise);
        }

        /// Any password a browser can submit arrives unchanged, whether it
        /// escapes everything or only what it must.
        #[test]
        fn password_round_trip(pass in "[ -~]{8,63}") {
            let full: String = pass.bytes().map(|b| format!("%{b:02X}")).collect();
            let browser: String = pass
                .bytes()
                .map(|b| match b {
                    b' ' => "+".to_string(),
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => (b as char).to_string(),
                    b => format!("%{b:02X}"),
                })
                .collect();
            for enc in [full, browser] {
                let c = credentials_from_form(&format!("ssid=NSA+Access+Point+%23236&password={enc}&panel=")).unwrap();
                prop_assert_eq!(&c.password, &pass);
                prop_assert_eq!(&c.ssid, "NSA Access Point #236");
            }
        }

        #[test]
        fn form_round_trip(ssid in "[ -~]{1,32}") {
            let enc: String = ssid.bytes().map(|b| format!("%{b:02X}")).collect();
            let c = credentials_from_form(&format!("ssid={enc}&password=")).unwrap();
            prop_assert_eq!(c.ssid, ssid);
        }
    }
}
