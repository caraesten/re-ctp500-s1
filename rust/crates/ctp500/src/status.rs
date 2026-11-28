//! Parser for the CTP500 `RS G 3` status record.
//!
//! Live response from a tested unit (exactly 38 bytes):
//!
//! ```text
//! HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,
//! ```
//!
//! Fields are comma-separated `KEY=VALUE` pairs. Unknown keys are preserved
//! in [`PrinterStatus::extra`].

/// Parsed printer status.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrinterStatus {
    /// Hardware/firmware version (`HV`).
    pub hv: Option<String>,
    /// Software version (`SV`).
    pub sv: Option<String>,
    /// Supply voltage in millivolts (`VOLT`).
    pub volt_mv: Option<u32>,
    /// Reported dot width/DPI field (`DPI`).
    pub dpi: Option<u32>,
    /// Unrecognised `KEY=VALUE` pairs.
    pub extra: Vec<(String, String)>,
    /// Raw ASCII text with NUL/control bytes removed.
    pub raw: String,
}

impl PrinterStatus {
    pub fn is_empty(&self) -> bool {
        self.hv.is_none()
            && self.sv.is_none()
            && self.volt_mv.is_none()
            && self.dpi.is_none()
            && self.extra.is_empty()
    }
}

fn leading_u32(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Parse a raw status response. Returns `None` if no `KEY=VALUE` field exists.
pub fn parse_status(bytes: &[u8]) -> Option<PrinterStatus> {
    let text: String = bytes
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|&&b| b == b'\n' || b == b'\r' || (0x20..=0x7E).contains(&b))
        .map(|&b| b as char)
        .collect();
    let raw = text.trim().to_string();
    if raw.is_empty() {
        return None;
    }

    let mut status = PrinterStatus {
        raw,
        ..Default::default()
    };
    let mut found = false;

    for field in status.raw.split(',') {
        let field = field.trim();
        if field.is_empty() {
            continue;
        }
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        found = true;
        match key.trim().to_ascii_uppercase().as_str() {
            "HV" => status.hv = Some(value.trim().to_string()),
            "SV" => status.sv = Some(value.trim().to_string()),
            "VOLT" => status.volt_mv = leading_u32(value.trim()),
            "DPI" => status.dpi = leading_u32(value.trim()),
            _ => status
                .extra
                .push((key.trim().to_string(), value.trim().to_string())),
        }
    }

    if found {
        Some(status)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_status() {
        let s = parse_status(b"HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,").unwrap();
        assert_eq!(s.hv.as_deref(), Some("V1.0A"));
        assert_eq!(s.sv.as_deref(), Some("V1.30"));
        assert_eq!(s.volt_mv, Some(8321));
        assert_eq!(s.dpi, Some(384));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn tolerates_partial_and_nuls() {
        let s = parse_status(b"HV=V1.0A,SV=V1.30\0\0\0").unwrap();
        assert_eq!(s.hv.as_deref(), Some("V1.0A"));
        assert_eq!(s.volt_mv, None);
    }

    #[test]
    fn unknown_keys_go_to_extra() {
        let s = parse_status(b"HV=V1.0A,TEMP=42,").unwrap();
        assert_eq!(s.extra, vec![("TEMP".into(), "42".into())]);
    }

    #[test]
    fn garbage_is_none() {
        assert!(parse_status(b"not a status").is_none());
        assert!(parse_status(b"").is_none());
    }
}
