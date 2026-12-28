uniffi::setup_scaffolding!();

use spooklink_protocol::{PairingPayload, ProtocolError};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingInfo {
    pub version: u32,
    pub pc_id: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub fingerprint: String,
    pub code: String,
    pub expires_at: i64,
}

#[derive(Debug, thiserror::Error, uniffi::Error, PartialEq, Eq)]
pub enum SpookLinkError {
    #[error("enlace de emparejamiento invalido")]
    InvalidPairingUri,
    #[error("version de protocolo no soportada")]
    UnsupportedVersion,
    #[error("huella TLS invalida")]
    InvalidFingerprint,
    #[error("el enlace de emparejamiento expiro")]
    PairingExpired,
}

#[uniffi::export]
pub fn parse_pairing_uri(uri: String) -> Result<PairingInfo, SpookLinkError> {
    let payload = PairingPayload::parse_uri(uri.trim()).map_err(map_protocol_error)?;
    if payload.version != spooklink_protocol::PROTOCOL_VERSION {
        return Err(SpookLinkError::UnsupportedVersion);
    }
    if !is_valid_fingerprint(&payload.fingerprint) {
        return Err(SpookLinkError::InvalidFingerprint);
    }
    if payload.port == 0 {
        return Err(SpookLinkError::InvalidPairingUri);
    }
    Ok(PairingInfo {
        version: payload.version,
        pc_id: payload.pc_id,
        hosts: payload.hosts,
        port: payload.port,
        fingerprint: payload.fingerprint.to_lowercase(),
        code: payload.code,
        expires_at: payload.expires_at,
    })
}

#[uniffi::export]
pub fn pairing_is_expired(expires_at: i64, now_epoch_seconds: i64) -> bool {
    now_epoch_seconds >= expires_at
}

#[uniffi::export]
pub fn is_valid_fingerprint(fingerprint: &str) -> bool {
    fingerprint.len() == 64 && fingerprint.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn map_protocol_error(error: ProtocolError) -> SpookLinkError {
    match error {
        ProtocolError::InvalidPairingUri => SpookLinkError::InvalidPairingUri,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_uri() -> String {
        "spooklink://pair?v=1&pc=pc-1&host=192.168.1.50,127.0.0.1&port=17891&fp=ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789&code=abc123&exp=1900000000".to_string()
    }

    #[test]
    fn parses_valid_pairing_uri() {
        let info = parse_pairing_uri(sample_uri()).expect("valid uri");
        assert_eq!(info.version, 1);
        assert_eq!(info.pc_id, "pc-1");
        assert_eq!(info.hosts, vec!["192.168.1.50", "127.0.0.1"]);
        assert_eq!(info.port, 17891);
        assert_eq!(
            info.fingerprint,
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
        assert_eq!(info.code, "abc123");
    }

    #[test]
    fn rejects_bad_fingerprint_and_version() {
        let bad_fp = sample_uri().replace("ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789", "xyz");
        assert_eq!(parse_pairing_uri(bad_fp), Err(SpookLinkError::InvalidFingerprint));

        let bad_version = sample_uri().replace("v=1", "v=2");
        assert_eq!(parse_pairing_uri(bad_version), Err(SpookLinkError::UnsupportedVersion));

        assert_eq!(parse_pairing_uri("http://nope".to_string()), Err(SpookLinkError::InvalidPairingUri));
    }

    #[test]
    fn expiration_uses_epoch_seconds() {
        assert!(!pairing_is_expired(200, 199));
        assert!(pairing_is_expired(200, 200));
        assert!(pairing_is_expired(200, 201));
    }
}
