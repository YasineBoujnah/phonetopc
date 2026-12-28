use std::sync::{Arc, Mutex};

use lanlink_protocol::pairing::PairingQrPayload;
use lanlink_protocol::{now_ms, TransportMode, PAIRING_TTL_MS, PROTOCOL_VERSION};
use rand::Rng;
use uuid::Uuid;

use crate::error::{CoreError, CoreResult};

#[derive(Debug, Clone)]
pub struct PairingSession {
    pub pin: String,
    pub secret: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

impl PairingSession {
    pub fn is_expired(&self, now: i64) -> bool {
        now > self.expires_at_ms
    }

    pub fn to_qr_payload(
        &self,
        host: &str,
        port: u16,
        cert_fingerprint_sha256: Option<String>,
        mode: TransportMode,
    ) -> PairingQrPayload {
        PairingQrPayload {
            version: PROTOCOL_VERSION,
            host: host.to_string(),
            port,
            pin: self.pin.clone(),
            secret: Some(self.secret.clone()),
            cert_fingerprint_sha256,
            mode,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PairingManager {
    active: Arc<Mutex<Option<PairingSession>>>,
    ttl_ms: i64,
}

impl Default for PairingManager {
    fn default() -> Self {
        Self::new(PAIRING_TTL_MS)
    }
}

impl PairingManager {
    pub fn new(ttl_ms: i64) -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
            ttl_ms,
        }
    }

    pub fn generate_session(&self) -> CoreResult<PairingSession> {
        let mut rng = rand::thread_rng();
        let pin_num: u32 = rng.gen_range(0..1_000_000);
        let pin = format!("{pin_num:06}");
        let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let created_at_ms = now_ms();
        let session = PairingSession {
            pin,
            secret,
            created_at_ms,
            expires_at_ms: created_at_ms + self.ttl_ms,
        };
        let mut guard = self
            .active
            .lock()
            .map_err(|_| CoreError::Internal("pairing mutex poisoned".into()))?;
        *guard = Some(session.clone());
        Ok(session)
    }

    pub fn current_session(&self) -> CoreResult<Option<PairingSession>> {
        let guard = self
            .active
            .lock()
            .map_err(|_| CoreError::Internal("pairing mutex poisoned".into()))?;
        let now = now_ms();
        Ok(guard.clone().filter(|s| !s.is_expired(now)))
    }

    /// Validates a 6-digit PIN and optional pairing secret. Keeps the session active only if
    /// invalid; clears single-use session upon successful pairing? Keep rotatable explicitly so
    /// multiple checks work, or consume on success (safer: consume on success).
    pub fn verify_and_consume(&self, pin: &str, secret: Option<&str>) -> CoreResult<()> {
        let mut guard = self
            .active
            .lock()
            .map_err(|_| CoreError::Internal("pairing mutex poisoned".into()))?;
        let Some(session) = guard.as_ref() else {
            return Err(CoreError::Unauthorized("no active pairing session".into()));
        };
        if session.is_expired(now_ms()) {
            *guard = None;
            return Err(CoreError::Unauthorized("pairing session expired".into()));
        }
        if !constant_time_eq(session.pin.as_bytes(), pin.trim().as_bytes()) {
            return Err(CoreError::Unauthorized("invalid pairing pin".into()));
        }
        if let Some(provided) = secret {
            if !constant_time_eq(session.secret.as_bytes(), provided.trim().as_bytes()) {
                return Err(CoreError::Unauthorized("invalid pairing secret".into()));
            }
        }
        *guard = None;
        Ok(())
    }
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
