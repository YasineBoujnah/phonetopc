//! Fixed 48-byte big-endian binary framing (`LLK1`) for WebSocket chunk streaming.

use crc32fast::Hasher as Crc32;
use thiserror::Error;
use uuid::Uuid;

use crate::PROTOCOL_VERSION;

pub const FRAME_MAGIC: &[u8; 4] = b"LLK1";
pub const FRAME_HEADER_LEN: usize = 48;
pub const FLAG_LAST_CHUNK: u16 = 0x0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameType {
    FileChunk = 1,
    FileChunkAck = 2,
}

impl TryFrom<u8> for FrameType {
    type Error = FrameError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::FileChunk),
            2 => Ok(Self::FileChunkAck),
            other => Err(FrameError::UnknownFrameType(other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryFrame {
    pub frame_type: FrameType,
    pub flags: u16,
    pub transfer_id: Uuid,
    pub chunk_index: u32,
    pub total_chunks: u32,
    pub payload: Vec<u8>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame too short: expected at least {expected} bytes, got {actual}")]
    TooShort { expected: usize, actual: usize },
    #[error("invalid frame magic")]
    InvalidMagic,
    #[error("unsupported protocol version: {0}")]
    UnsupportedVersion(u8),
    #[error("unknown frame type: {0}")]
    UnknownFrameType(u8),
    #[error("crc32 mismatch: expected {expected:#010x}, got {actual:#010x}")]
    CrcMismatch { expected: u32, actual: u32 },
}

fn crc32(data: &[u8]) -> u32 {
    let mut hasher = Crc32::new();
    hasher.update(data);
    hasher.finalize()
}

impl BinaryFrame {
    pub fn file_chunk(
        transfer_id: Uuid,
        chunk_index: u32,
        total_chunks: u32,
        is_last: bool,
        payload: Vec<u8>,
    ) -> Self {
        Self {
            frame_type: FrameType::FileChunk,
            flags: if is_last { FLAG_LAST_CHUNK } else { 0 },
            transfer_id,
            chunk_index,
            total_chunks,
            payload,
        }
    }

    pub fn is_last(&self) -> bool {
        (self.flags & FLAG_LAST_CHUNK) != 0
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FRAME_HEADER_LEN + self.payload.len());
        out.extend_from_slice(FRAME_MAGIC);
        out.push(PROTOCOL_VERSION);
        out.push(self.frame_type as u8);
        out.extend_from_slice(&self.flags.to_be_bytes());
        out.extend_from_slice(self.transfer_id.as_bytes());
        out.extend_from_slice(&self.chunk_index.to_be_bytes());
        out.extend_from_slice(&self.total_chunks.to_be_bytes());
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&crc32(&self.payload).to_be_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, FrameError> {
        if bytes.len() < FRAME_HEADER_LEN {
            return Err(FrameError::TooShort {
                expected: FRAME_HEADER_LEN,
                actual: bytes.len(),
            });
        }
        if &bytes[0..4] != FRAME_MAGIC {
            return Err(FrameError::InvalidMagic);
        }
        let version = bytes[4];
        if version != PROTOCOL_VERSION {
            return Err(FrameError::UnsupportedVersion(version));
        }
        let frame_type = FrameType::try_from(bytes[5])?;
        let flags = u16::from_be_bytes([bytes[6], bytes[7]]);
        let mut id_bytes = [0u8; 16];
        id_bytes.copy_from_slice(&bytes[8..24]);
        let transfer_id = Uuid::from_bytes(id_bytes);
        let chunk_index = u32::from_be_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        let total_chunks = u32::from_be_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
        let payload_len = u32::from_be_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]) as usize;
        let expected_crc = u32::from_be_bytes([bytes[36], bytes[37], bytes[38], bytes[39]]);
        let total_needed = FRAME_HEADER_LEN.saturating_add(payload_len);
        if bytes.len() < total_needed {
            return Err(FrameError::TooShort {
                expected: total_needed,
                actual: bytes.len(),
            });
        }
        let payload = bytes[FRAME_HEADER_LEN..total_needed].to_vec();
        let actual_crc = crc32(&payload);
        if actual_crc != expected_crc {
            return Err(FrameError::CrcMismatch {
                expected: expected_crc,
                actual: actual_crc,
            });
        }
        Ok(Self {
            frame_type,
            flags,
            transfer_id,
            chunk_index,
            total_chunks,
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_frame_round_trip() {
        let id = Uuid::new_v4();
        let frame = BinaryFrame::file_chunk(id, 2, 5, false, b"chunk-bytes-123".to_vec());
        let encoded = frame.encode();
        assert_eq!(encoded.len(), FRAME_HEADER_LEN + 15);
        assert_eq!(&encoded[0..4], b"LLK1");
        let decoded = BinaryFrame::decode(&encoded).unwrap();
        assert_eq!(decoded, frame);
        assert!(!decoded.is_last());
    }

    #[test]
    fn binary_frame_detects_corruption() {
        let id = Uuid::new_v4();
        let mut encoded = BinaryFrame::file_chunk(id, 0, 1, true, b"hello".to_vec()).encode();
        *encoded.last_mut().unwrap() ^= 0xFF;
        let err = BinaryFrame::decode(&encoded).unwrap_err();
        assert!(matches!(err, FrameError::CrcMismatch { .. }));
    }

    #[test]
    fn binary_frame_rejects_bad_magic_and_short_buffer() {
        assert!(matches!(
            BinaryFrame::decode(b"short"),
            Err(FrameError::TooShort { .. })
        ));
        let mut buf = BinaryFrame::file_chunk(Uuid::new_v4(), 0, 1, true, vec![]).encode();
        buf[0] = b'X';
        assert_eq!(BinaryFrame::decode(&buf), Err(FrameError::InvalidMagic));
    }
}
