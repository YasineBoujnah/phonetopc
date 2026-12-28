//! Pairing QR URI encoding/decoding (`lanlink://pair?...`).

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::{TransportMode, PROTOCOL_VERSION};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingQrPayload {
    pub version: u8,
    pub host: String,
    pub port: u16,
    pub pin: String,
    pub secret: Option<String>,
    pub cert_fingerprint_sha256: Option<String>,
    pub mode: TransportMode,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PairingUriError {
    #[error("invalid uri: {0}")]
    InvalidUri(String),
    #[error("unsupported scheme: expected lanlink")]
    UnsupportedScheme,
    #[error("missing required field: {0}")]
    MissingField(&'static str),
    #[error("invalid port")]
    InvalidPort,
    #[error("invalid pin: expected 6 digits")]
    InvalidPin,
}

impl PairingQrPayload {
    pub fn to_uri(&self) -> String {
        let mut url = Url::parse("lanlink://pair").expect("static valid url");
        let mode_str = match self.mode {
            TransportMode::Wifi => "wifi",
            TransportMode::Usb => "usb",
            TransportMode::Unknown => "wifi",
        };
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("v", &self.version.to_string());
            pairs.append_pair("host", &self.host);
            pairs.append_pair("port", &self.port.to_string());
            pairs.append_pair("pin", &self.pin);
            pairs.append_pair("mode", mode_str);
            if let Some(secret) = &self.secret {
                pairs.append_pair("secret", secret);
            }
            if let Some(fp) = &self.cert_fingerprint_sha256 {
                pairs.append_pair("fp", fp);
            }
        }
        url.to_string()
    }

    pub fn from_uri(input: &str) -> Result<Self, PairingUriError> {
        let url = Url::parse(input.trim()).map_err(|e| PairingUriError::InvalidUri(e.to_string()))?;
        if url.scheme() != "lanlink" {
            return Err(PairingUriError::UnsupportedScheme);
        }
        let mut version = PROTOCOL_VERSION;
        let mut host = None;
        let mut port = None;
        let mut pin = None;
        let mut secret = None;
        let mut fp = None;
        let mut mode = TransportMode::Wifi;

        for (k, v) in url.query_pairs() {
            match k.as_ref() {
                "v" => {
                    version = v
                        .parse::<u8>()
                        .map_err(|_| PairingUriError::InvalidUri("invalid version".into()))?
                }
                "host" => host = Some(v.into_owned()),
                "port" => {
                    port = Some(v.parse::<u16>().map_err(|_| PairingUriError::InvalidPort)?)
                }
                "pin" => pin = Some(v.into_owned()),
                "secret" => secret = Some(v.into_owned()),
                "fp" => fp = Some(v.into_owned()),
                "mode" => {
                    mode = match v.as_ref() {
                        "usb" => TransportMode::Usb,
                        "wifi" => TransportMode::Wifi,
                        _ => TransportMode::Unknown,
                    }
                }
                _ => {}
            }
        }

        let host = host.filter(|h| !h.is_empty()).ok_or(PairingUriError::MissingField("host"))?;
        let port = port.ok_or(PairingUriError::MissingField("port"))?;
        let pin = pin.ok_or(PairingUriError::MissingField("pin"))?;
        if pin.len() != 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
            return Err(PairingUriError::InvalidPin);
        }

        Ok(Self {
            version,
            host,
            port,
            pin,
            secret,
            cert_fingerprint_sha256: fp,
            mode,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_uri_round_trip() {
        let p = PairingQrPayload {
            version: 1,
            host: "192.168.1.42".into(),
            port: 53317,
            pin: "482910".into(),
            secret: Some("sec-abc123".into()),
            cert_fingerprint_sha256: Some("deadbeef".repeat(8)),
            mode: TransportMode::Wifi,
        };
        let uri = p.to_uri();
        assert!(uri.starts_with("lanlink://pair?"));
        let decoded = PairingQrPayload::from_uri(&uri).unwrap();
        assert_eq!(decoded, p);
    }

    #[test]
    fn pairing_uri_rejects_bad_pin() {
        let err = PairingQrPayload::from_uri("lanlink://pair?v=1&host=127.0.0.1&port=53317&pin=12a")
            .unwrap_err();
        assert_eq!(err, PairingUriError::InvalidPin);
    }
}
