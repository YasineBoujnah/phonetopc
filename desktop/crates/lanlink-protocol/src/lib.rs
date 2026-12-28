//! Shared wire protocol types, binary chunk framing, and pairing URI helpers for LANLink.

pub mod frame;
pub mod pairing;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const PROTOCOL_VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 53317;
pub const USB_LOOPBACK_HOST: &str = "127.0.0.1";
pub const MDNS_SERVICE_TYPE: &str = "_lanlink._tcp.local.";
pub const DEFAULT_CHUNK_SIZE: u32 = 256 * 1024;
pub const MIN_CHUNK_SIZE: u32 = 4 * 1024;
pub const MAX_CHUNK_SIZE: u32 = 8 * 1024 * 1024;
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
pub const PAIRING_TTL_MS: i64 = 300_000;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn calculate_total_chunks(file_size: u64, chunk_size: u32) -> u32 {
    if file_size == 0 {
        return 0;
    }
    let cs = chunk_size.max(1) as u64;
    file_size.div_ceil(cs) as u32
}

/// Sanitize a peer-supplied file name to prevent path traversal or empty names.
pub fn sanitize_file_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let candidate = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .replace('\0', "");
    let filtered: String = candidate
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = filtered.trim().trim_matches('.');
    if clean.is_empty() || clean == "." || clean == ".." {
        format!("file-{}", Uuid::new_v4().simple())
    } else {
        clean.chars().take(180).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportMode {
    Wifi,
    Usb,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Message,
    Note,
    Link,
}

impl Default for MessageKind {
    fn default() -> Self {
        Self::Message
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Upload,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    Pending,
    Active,
    Paused,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub ok: bool,
    pub protocol_version: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub protocol_version: u8,
    pub device_id: String,
    pub device_name: String,
    pub os: String,
    pub port: u16,
    pub tls_enabled: bool,
    pub cert_fingerprint_sha256: Option<String>,
    pub transport_hints: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub protocol_version: u8,
    pub pin: String,
    pub pairing_secret: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResponse {
    pub protocol_version: u8,
    pub token: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub cert_fingerprint_sha256: Option<String>,
    pub expires_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub paired_at_ms: i64,
    pub last_seen_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateMessageRequest {
    pub body: String,
    #[serde(default)]
    pub kind: MessageKind,
    pub sender_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageItem {
    pub id: String,
    pub sender_device_id: String,
    pub sender_name: String,
    pub kind: MessageKind,
    pub body: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetClipboardRequest {
    pub text: String,
    pub source_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardSnapshot {
    pub text: String,
    pub updated_at_ms: i64,
    pub source_device_id: String,
    pub source_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferInitRequest {
    pub protocol_version: u8,
    pub transfer_id: Option<String>,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub file_size: u64,
    pub chunk_size: Option<u32>,
    pub sha256: String,
    pub direction: TransferDirection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRecord {
    pub id: String,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub file_size: u64,
    pub chunk_size: u32,
    pub total_chunks: u32,
    pub bytes_transferred: u64,
    pub sha256: String,
    pub verified_sha256: Option<String>,
    pub direction: TransferDirection,
    pub status: TransferStatus,
    pub peer_device_id: String,
    pub saved_path: Option<String>,
    pub error: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferInitResponse {
    pub transfer: TransferRecord,
    pub received_chunks: Vec<u32>,
    pub missing_chunks: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkUploadAck {
    pub transfer_id: String,
    pub chunk_index: u32,
    pub bytes_transferred: u64,
    pub total_chunks: u32,
    pub completed_chunks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub protocol_version: u8,
    pub id: String,
    pub timestamp_ms: i64,
    pub sender_device_id: Option<String>,
    pub payload: WsPayload,
}

impl Envelope {
    pub fn new(sender_device_id: Option<String>, payload: WsPayload) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_ms(),
            sender_device_id,
            payload,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsPayload {
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    Hello {
        device_id: String,
        device_name: String,
        transport: TransportMode,
    },
    MessageCreated {
        message: MessageItem,
    },
    ClipboardUpdated {
        clipboard: ClipboardSnapshot,
    },
    TransferUpdated {
        transfer: TransferRecord,
    },
    TransferChunkAck {
        transfer_id: String,
        chunk_index: u32,
        received_bytes: u64,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_round_trip_json() {
        let msg = MessageItem {
            id: Uuid::new_v4().to_string(),
            sender_device_id: "phone-1".into(),
            sender_name: "Pixel".into(),
            kind: MessageKind::Note,
            body: "hello from phone".into(),
            created_at_ms: 1700000000000,
        };
        let env = Envelope::new(Some("phone-1".into()), WsPayload::MessageCreated { message: msg.clone() });
        let raw = serde_json::to_string(&env).unwrap();
        assert!(raw.contains("\"protocol_version\":1"));
        assert!(raw.contains("\"type\":\"message_created\""));
        let decoded: Envelope = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded.payload, WsPayload::MessageCreated { message: msg });
    }

    #[test]
    fn sanitize_file_name_blocks_traversal_and_controls() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("C:\\Users\\a\\doc:1?.pdf"), "doc_1_.pdf");
        assert!(sanitize_file_name("...").starts_with("file-"));
        assert_eq!(sanitize_file_name("photo_01.jpg"), "photo_01.jpg");
    }

    #[test]
    fn chunk_count_handles_zero_exact_and_remainder() {
        assert_eq!(calculate_total_chunks(0, 262_144), 0);
        assert_eq!(calculate_total_chunks(262_144, 262_144), 1);
        assert_eq!(calculate_total_chunks(262_145, 262_144), 2);
    }
}
