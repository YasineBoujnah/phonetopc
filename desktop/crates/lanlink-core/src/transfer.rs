use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use lanlink_protocol::{
    calculate_total_chunks, now_ms, sanitize_file_name, sha256_hex, ChunkUploadAck,
    TransferDirection, TransferInitRequest, TransferInitResponse, TransferRecord, TransferStatus,
    DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{CoreError, CoreResult};
use crate::storage::Storage;

#[derive(Clone)]
pub struct TransferManager {
    storage: Storage,
    downloads_dir: PathBuf,
    temp_dir: PathBuf,
}

impl TransferManager {
    pub fn new(storage: Storage, downloads_dir: PathBuf) -> CoreResult<Self> {
        let temp_dir = downloads_dir.join(".lanlink-parts");
        fs::create_dir_all(&downloads_dir)?;
        fs::create_dir_all(&temp_dir)?;
        Ok(Self {
            storage,
            downloads_dir,
            temp_dir,
        })
    }

    pub fn downloads_dir(&self) -> &Path {
        &self.downloads_dir
    }

    fn part_path(&self, transfer_id: &str) -> PathBuf {
        self.temp_dir.join(format!("{transfer_id}.part"))
    }

    pub fn init_transfer(
        &self,
        peer_device_id: &str,
        req: TransferInitRequest,
    ) -> CoreResult<TransferInitResponse> {
        if req.sha256.len() != 64 || !req.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(CoreError::BadRequest(
                "sha256 must be a 64-character hex string".into(),
            ));
        }

        // Resume existing transfer if transfer_id matches a persisted record.
        if let Some(existing_id) = req.transfer_id.as_deref() {
            if let Some(record) = self.storage.get_transfer(existing_id)? {
                if record.status == TransferStatus::Cancelled {
                    return Err(CoreError::Conflict("transfer was cancelled".into()));
                }
                let received_chunks = self.storage.list_received_chunks(existing_id)?;
                let received_set: HashSet<u32> = received_chunks.iter().copied().collect();
                let missing_chunks = (0..record.total_chunks)
                    .filter(|i| !received_set.contains(i))
                    .collect();
                return Ok(TransferInitResponse {
                    transfer: record,
                    received_chunks,
                    missing_chunks,
                });
            }
        }

        let chunk_size = req
            .chunk_size
            .unwrap_or(DEFAULT_CHUNK_SIZE)
            .clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE);
        let total_chunks = calculate_total_chunks(req.file_size, chunk_size);
        let id = req
            .transfer_id
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let file_name = sanitize_file_name(&req.file_name);
        let now = now_ms();

        let record = TransferRecord {
            id: id.clone(),
            file_name,
            mime_type: req.mime_type,
            file_size: req.file_size,
            chunk_size,
            total_chunks,
            bytes_transferred: 0,
            sha256: req.sha256.to_lowercase(),
            verified_sha256: None,
            direction: req.direction,
            status: TransferStatus::Pending,
            peer_device_id: peer_device_id.to_string(),
            saved_path: None,
            error: None,
            created_at_ms: now,
            updated_at_ms: now,
        };

        if req.direction == TransferDirection::Upload {
            let part = self.part_path(&id);
            let f = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(part)?;
            f.set_len(req.file_size)?;
        }

        self.storage.upsert_transfer(&record)?;
        let missing_chunks: Vec<u32> = (0..total_chunks).collect();
        Ok(TransferInitResponse {
            transfer: record,
            received_chunks: Vec::new(),
            missing_chunks,
        })
    }

    /// Stage a local desktop file as a downloadable transfer for paired phones.
    pub fn stage_local_file(&self, file_path: &Path, peer_device_id: &str) -> CoreResult<TransferRecord> {
        if !file_path.exists() || !file_path.is_file() {
            return Err(CoreError::NotFound(format!(
                "file not found: {}",
                file_path.display()
            )));
        }
        let file_size = file_path.metadata()?.len();
        let sha256 = sha256_file(file_path)?;
        let file_name = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(sanitize_file_name)
            .unwrap_or_else(|| "shared-file".into());
        let chunk_size = DEFAULT_CHUNK_SIZE;
        let total_chunks = calculate_total_chunks(file_size, chunk_size);
        let now = now_ms();
        let record = TransferRecord {
            id: Uuid::new_v4().to_string(),
            file_name,
            mime_type: None,
            file_size,
            chunk_size,
            total_chunks,
            bytes_transferred: file_size,
            sha256: sha256.clone(),
            verified_sha256: Some(sha256),
            direction: TransferDirection::Download,
            status: TransferStatus::Completed,
            peer_device_id: peer_device_id.to_string(),
            saved_path: Some(file_path.canonicalize()?.to_string_lossy().into_owned()),
            error: None,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.storage.upsert_transfer(&record)?;
        Ok(record)
    }

    pub fn write_chunk(
        &self,
        transfer_id: &str,
        chunk_index: u32,
        data: &[u8],
        expected_chunk_sha256: Option<&str>,
    ) -> CoreResult<(ChunkUploadAck, TransferRecord)> {
        let record = self
            .storage
            .get_transfer(transfer_id)?
            .ok_or_else(|| CoreError::NotFound(format!("transfer {transfer_id} not found")))?;
        if record.direction != TransferDirection::Upload {
            return Err(CoreError::BadRequest(
                "cannot upload chunks to a download transfer".into(),
            ));
        }
        if record.status == TransferStatus::Cancelled {
            return Err(CoreError::Conflict("transfer was cancelled".into()));
        }
        if record.status == TransferStatus::Completed {
            return Err(CoreError::Conflict("transfer already completed".into()));
        }
        if chunk_index >= record.total_chunks {
            return Err(CoreError::BadRequest(format!(
                "chunk index {chunk_index} out of bounds (total {})",
                record.total_chunks
            )));
        }
        let expected_len = expected_chunk_len(&record, chunk_index);
        if data.len() as u64 != expected_len {
            return Err(CoreError::BadRequest(format!(
                "chunk {chunk_index} size mismatch: expected {expected_len}, got {}",
                data.len()
            )));
        }

        let actual_sha = sha256_hex(data);
        if let Some(expected) = expected_chunk_sha256 {
            if !expected.eq_ignore_ascii_case(&actual_sha) {
                return Err(CoreError::ChecksumMismatch {
                    expected: expected.to_lowercase(),
                    actual: actual_sha,
                });
            }
        }

        let part = self.part_path(transfer_id);
        let mut file = OpenOptions::new().write(true).create(true).open(&part)?;
        let offset = chunk_index as u64 * record.chunk_size as u64;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(data)?;
        file.flush()?;

        let (bytes_transferred, completed_chunks) =
            self.storage
                .record_chunk(transfer_id, chunk_index, data.len(), Some(&actual_sha))?;
        let updated = self
            .storage
            .get_transfer(transfer_id)?
            .ok_or_else(|| CoreError::Internal("transfer disappeared".into()))?;
        Ok((
            ChunkUploadAck {
                transfer_id: transfer_id.to_string(),
                chunk_index,
                bytes_transferred,
                total_chunks: record.total_chunks,
                completed_chunks,
            },
            updated,
        ))
    }

    pub fn read_chunk(&self, transfer_id: &str, chunk_index: u32) -> CoreResult<Vec<u8>> {
        let record = self
            .storage
            .get_transfer(transfer_id)?
            .ok_or_else(|| CoreError::NotFound(format!("transfer {transfer_id} not found")))?;
        if chunk_index >= record.total_chunks {
            return Err(CoreError::BadRequest(format!(
                "chunk index {chunk_index} out of bounds (total {})",
                record.total_chunks
            )));
        }
        let path = record
            .saved_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| CoreError::Conflict("transfer file not yet available".into()))?;
        let mut file = File::open(path)?;
        let offset = chunk_index as u64 * record.chunk_size as u64;
        let len = expected_chunk_len(&record, chunk_index) as usize;
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf)?;
        Ok(buf)
    }

    pub fn complete_transfer(&self, transfer_id: &str) -> CoreResult<TransferRecord> {
        let mut record = self
            .storage
            .get_transfer(transfer_id)?
            .ok_or_else(|| CoreError::NotFound(format!("transfer {transfer_id} not found")))?;
        if record.status == TransferStatus::Cancelled {
            return Err(CoreError::Conflict("transfer was cancelled".into()));
        }
        if record.status == TransferStatus::Completed {
            return Ok(record);
        }

        let received = self.storage.list_received_chunks(transfer_id)?;
        if received.len() as u32 != record.total_chunks {
            return Err(CoreError::BadRequest(format!(
                "missing chunks: received {} of {}",
                received.len(),
                record.total_chunks
            )));
        }

        let part = self.part_path(transfer_id);
        let actual_sha = sha256_file(&part)?;
        if !actual_sha.eq_ignore_ascii_case(&record.sha256) {
            record.status = TransferStatus::Failed;
            record.verified_sha256 = Some(actual_sha.clone());
            record.error = Some("SHA-256 checksum mismatch".into());
            record.updated_at_ms = now_ms();
            self.storage.upsert_transfer(&record)?;
            return Err(CoreError::ChecksumMismatch {
                expected: record.sha256,
                actual: actual_sha,
            });
        }

        let dest = unique_destination_path(&self.downloads_dir, &record.file_name);
        if fs::rename(&part, &dest).is_err() {
            fs::copy(&part, &dest)?;
            let _ = fs::remove_file(&part);
        }

        record.status = TransferStatus::Completed;
        record.bytes_transferred = record.file_size;
        record.verified_sha256 = Some(actual_sha);
        record.saved_path = Some(dest.to_string_lossy().into_owned());
        record.error = None;
        record.updated_at_ms = now_ms();
        self.storage.upsert_transfer(&record)?;
        Ok(record)
    }

    pub fn cancel_transfer(&self, transfer_id: &str) -> CoreResult<TransferRecord> {
        let mut record = self
            .storage
            .get_transfer(transfer_id)?
            .ok_or_else(|| CoreError::NotFound(format!("transfer {transfer_id} not found")))?;
        if record.status == TransferStatus::Completed {
            return Err(CoreError::Conflict("cannot cancel completed transfer".into()));
        }
        let part = self.part_path(transfer_id);
        if part.exists() {
            let _ = fs::remove_file(&part);
        }
        record.status = TransferStatus::Cancelled;
        record.error = Some("cancelled by user".into());
        record.updated_at_ms = now_ms();
        self.storage.upsert_transfer(&record)?;
        Ok(record)
    }
}

pub fn expected_chunk_len(record: &TransferRecord, chunk_index: u32) -> u64 {
    if record.total_chunks == 0 {
        return 0;
    }
    let start = chunk_index as u64 * record.chunk_size as u64;
    let remaining = record.file_size.saturating_sub(start);
    remaining.min(record.chunk_size as u64)
}

pub fn sha256_file(path: &Path) -> CoreResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn unique_destination_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(file_name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str());
    for i in 1..10_000 {
        let next = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let p = dir.join(next);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{}-{file_name}", Uuid::new_v4().simple()))
}
