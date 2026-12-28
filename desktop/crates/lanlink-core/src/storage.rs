use std::path::Path;
use std::sync::{Arc, Mutex};

use lanlink_protocol::{
    now_ms, sha256_hex, ClipboardSnapshot, MessageItem, MessageKind, PairedDevice,
    TransferDirection, TransferRecord, TransferStatus,
};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::error::{CoreError, CoreResult};

#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
}

impl Storage {
    pub fn open(db_path: &Path) -> CoreResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        storage.migrate()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> CoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        storage.migrate()?;
        Ok(storage)
    }

    fn lock(&self) -> CoreResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CoreError::Internal("sqlite mutex poisoned".into()))
    }

    fn migrate(&self) -> CoreResult<()> {
        let conn = self.lock()?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS paired_devices (
                device_id TEXT PRIMARY KEY,
                device_name TEXT NOT NULL,
                platform TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                paired_at_ms INTEGER NOT NULL,
                last_seen_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                sender_device_id TEXT NOT NULL,
                sender_name TEXT NOT NULL,
                kind TEXT NOT NULL,
                body TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clipboard_history (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                text TEXT NOT NULL,
                source_device_id TEXT NOT NULL,
                source_name TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS transfers (
                id TEXT PRIMARY KEY,
                file_name TEXT NOT NULL,
                mime_type TEXT,
                file_size INTEGER NOT NULL,
                chunk_size INTEGER NOT NULL,
                total_chunks INTEGER NOT NULL,
                bytes_transferred INTEGER NOT NULL,
                sha256 TEXT NOT NULL,
                verified_sha256 TEXT,
                direction TEXT NOT NULL,
                status TEXT NOT NULL,
                peer_device_id TEXT NOT NULL,
                saved_path TEXT,
                error TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS transfer_chunks (
                transfer_id TEXT NOT NULL,
                chunk_index INTEGER NOT NULL,
                chunk_size INTEGER NOT NULL,
                chunk_sha256 TEXT,
                PRIMARY KEY (transfer_id, chunk_index),
                FOREIGN KEY (transfer_id) REFERENCES transfers(id) ON DELETE CASCADE
            );
            ",
        )?;
        Ok(())
    }

    pub fn get_or_create_device_id(&self) -> CoreResult<String> {
        let conn = self.lock()?;
        if let Some(id) = conn
            .query_row("SELECT value FROM meta WHERE key = 'device_id'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        {
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('device_id', ?1)",
            params![id],
        )?;
        Ok(id)
    }

    pub fn upsert_paired_device(
        &self,
        device_id: &str,
        device_name: &str,
        platform: &str,
        plain_token: &str,
    ) -> CoreResult<PairedDevice> {
        let conn = self.lock()?;
        let now = now_ms();
        let token_hash = sha256_hex(plain_token.as_bytes());
        conn.execute(
            "INSERT INTO paired_devices (device_id, device_name, platform, token_hash, paired_at_ms, last_seen_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(device_id) DO UPDATE SET
               device_name = excluded.device_name,
               platform = excluded.platform,
               token_hash = excluded.token_hash,
               last_seen_ms = excluded.last_seen_ms",
            params![device_id, device_name, platform, token_hash, now],
        )?;
        Ok(PairedDevice {
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            platform: platform.to_string(),
            paired_at_ms: now,
            last_seen_ms: now,
        })
    }

    pub fn authenticate_token(&self, plain_token: &str) -> CoreResult<Option<PairedDevice>> {
        let token_hash = sha256_hex(plain_token.as_bytes());
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT device_id, device_name, platform, paired_at_ms, last_seen_ms
                 FROM paired_devices WHERE token_hash = ?1",
                params![token_hash],
                |r| {
                    Ok(PairedDevice {
                        device_id: r.get(0)?,
                        device_name: r.get(1)?,
                        platform: r.get(2)?,
                        paired_at_ms: r.get(3)?,
                        last_seen_ms: r.get(4)?,
                    })
                },
            )
            .optional()?;
        if let Some(ref dev) = row {
            let now = now_ms();
            let _ = conn.execute(
                "UPDATE paired_devices SET last_seen_ms = ?1 WHERE device_id = ?2",
                params![now, dev.device_id],
            );
        }
        Ok(row)
    }

    pub fn list_devices(&self) -> CoreResult<Vec<PairedDevice>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT device_id, device_name, platform, paired_at_ms, last_seen_ms
             FROM paired_devices ORDER BY last_seen_ms DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PairedDevice {
                    device_id: r.get(0)?,
                    device_name: r.get(1)?,
                    platform: r.get(2)?,
                    paired_at_ms: r.get(3)?,
                    last_seen_ms: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn revoke_device(&self, device_id: &str) -> CoreResult<bool> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "DELETE FROM paired_devices WHERE device_id = ?1",
            params![device_id],
        )?;
        Ok(changed > 0)
    }

    pub fn insert_message(&self, msg: &MessageItem) -> CoreResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO messages (id, sender_device_id, sender_name, kind, body, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                msg.id,
                msg.sender_device_id,
                msg.sender_name,
                kind_to_str(msg.kind),
                msg.body,
                msg.created_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn list_messages(&self, since_id: Option<&str>, limit: usize) -> CoreResult<Vec<MessageItem>> {
        let conn = self.lock()?;
        let capped = limit.clamp(1, 500) as i64;
        let since_seq: Option<i64> = if let Some(sid) = since_id {
            conn.query_row("SELECT seq FROM messages WHERE id = ?1", params![sid], |r| {
                r.get(0)
            })
            .optional()?
        } else {
            None
        };

        let mut stmt = conn.prepare(
            "SELECT id, sender_device_id, sender_name, kind, body, created_at_ms
             FROM messages
             WHERE (?1 IS NULL OR seq > ?1)
             ORDER BY seq ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![since_seq, capped], |r| {
                let kind_str: String = r.get(3)?;
                Ok(MessageItem {
                    id: r.get(0)?,
                    sender_device_id: r.get(1)?,
                    sender_name: r.get(2)?,
                    kind: str_to_kind(&kind_str),
                    body: r.get(4)?,
                    created_at_ms: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn save_clipboard(&self, snap: &ClipboardSnapshot) -> CoreResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO clipboard_history (text, source_device_id, source_name, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![snap.text, snap.source_device_id, snap.source_name, snap.updated_at_ms],
        )?;
        Ok(())
    }

    pub fn latest_clipboard(&self) -> CoreResult<Option<ClipboardSnapshot>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT text, updated_at_ms, source_device_id, source_name
                 FROM clipboard_history ORDER BY seq DESC LIMIT 1",
                [],
                |r| {
                    Ok(ClipboardSnapshot {
                        text: r.get(0)?,
                        updated_at_ms: r.get(1)?,
                        source_device_id: r.get(2)?,
                        source_name: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_transfer(&self, tr: &TransferRecord) -> CoreResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO transfers (
                id, file_name, mime_type, file_size, chunk_size, total_chunks,
                bytes_transferred, sha256, verified_sha256, direction, status,
                peer_device_id, saved_path, error, created_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
                bytes_transferred = excluded.bytes_transferred,
                verified_sha256 = excluded.verified_sha256,
                status = excluded.status,
                saved_path = excluded.saved_path,
                error = excluded.error,
                updated_at_ms = excluded.updated_at_ms",
            params![
                tr.id,
                tr.file_name,
                tr.mime_type,
                tr.file_size as i64,
                tr.chunk_size as i64,
                tr.total_chunks as i64,
                tr.bytes_transferred as i64,
                tr.sha256,
                tr.verified_sha256,
                dir_to_str(tr.direction),
                status_to_str(tr.status),
                tr.peer_device_id,
                tr.saved_path,
                tr.error,
                tr.created_at_ms,
                tr.updated_at_ms,
            ],
        )?;
        Ok(())
    }

    pub fn get_transfer(&self, transfer_id: &str) -> CoreResult<Option<TransferRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, file_name, mime_type, file_size, chunk_size, total_chunks,
                    bytes_transferred, sha256, verified_sha256, direction, status,
                    peer_device_id, saved_path, error, created_at_ms, updated_at_ms
             FROM transfers WHERE id = ?1",
            params![transfer_id],
            map_transfer_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_transfers(&self) -> CoreResult<Vec<TransferRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, file_name, mime_type, file_size, chunk_size, total_chunks,
                    bytes_transferred, sha256, verified_sha256, direction, status,
                    peer_device_id, saved_path, error, created_at_ms, updated_at_ms
             FROM transfers ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], map_transfer_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn record_chunk(
        &self,
        transfer_id: &str,
        chunk_index: u32,
        chunk_size: usize,
        chunk_sha256: Option<&str>,
    ) -> CoreResult<(u64, u32)> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO transfer_chunks (transfer_id, chunk_index, chunk_size, chunk_sha256)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(transfer_id, chunk_index) DO UPDATE SET
               chunk_size = excluded.chunk_size,
               chunk_sha256 = excluded.chunk_sha256",
            params![transfer_id, chunk_index as i64, chunk_size as i64, chunk_sha256],
        )?;
        let (bytes, count): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(chunk_size), 0), COUNT(*) FROM transfer_chunks WHERE transfer_id = ?1",
            params![transfer_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let now = now_ms();
        conn.execute(
            "UPDATE transfers SET bytes_transferred = ?1, status = 'active', updated_at_ms = ?2 WHERE id = ?3",
            params![bytes, now, transfer_id],
        )?;
        Ok((bytes as u64, count as u32))
    }

    pub fn list_received_chunks(&self, transfer_id: &str) -> CoreResult<Vec<u32>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT chunk_index FROM transfer_chunks WHERE transfer_id = ?1 ORDER BY chunk_index ASC",
        )?;
        let rows = stmt
            .query_map(params![transfer_id], |r| Ok(r.get::<_, i64>(0)? as u32))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

fn map_transfer_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TransferRecord> {
    let dir_s: String = r.get(9)?;
    let status_s: String = r.get(10)?;
    Ok(TransferRecord {
        id: r.get(0)?,
        file_name: r.get(1)?,
        mime_type: r.get(2)?,
        file_size: r.get::<_, i64>(3)? as u64,
        chunk_size: r.get::<_, i64>(4)? as u32,
        total_chunks: r.get::<_, i64>(5)? as u32,
        bytes_transferred: r.get::<_, i64>(6)? as u64,
        sha256: r.get(7)?,
        verified_sha256: r.get(8)?,
        direction: str_to_dir(&dir_s),
        status: str_to_status(&status_s),
        peer_device_id: r.get(11)?,
        saved_path: r.get(12)?,
        error: r.get(13)?,
        created_at_ms: r.get(14)?,
        updated_at_ms: r.get(15)?,
    })
}

fn kind_to_str(k: MessageKind) -> &'static str {
    match k {
        MessageKind::Message => "message",
        MessageKind::Note => "note",
        MessageKind::Link => "link",
    }
}

fn str_to_kind(s: &str) -> MessageKind {
    match s {
        "note" => MessageKind::Note,
        "link" => MessageKind::Link,
        _ => MessageKind::Message,
    }
}

fn dir_to_str(d: TransferDirection) -> &'static str {
    match d {
        TransferDirection::Upload => "upload",
        TransferDirection::Download => "download",
    }
}

fn str_to_dir(s: &str) -> TransferDirection {
    match s {
        "download" => TransferDirection::Download,
        _ => TransferDirection::Upload,
    }
}

fn status_to_str(s: TransferStatus) -> &'static str {
    match s {
        TransferStatus::Pending => "pending",
        TransferStatus::Active => "active",
        TransferStatus::Paused => "paused",
        TransferStatus::Verifying => "verifying",
        TransferStatus::Completed => "completed",
        TransferStatus::Failed => "failed",
        TransferStatus::Cancelled => "cancelled",
    }
}

fn str_to_status(s: &str) -> TransferStatus {
    match s {
        "active" => TransferStatus::Active,
        "paused" => TransferStatus::Paused,
        "verifying" => TransferStatus::Verifying,
        "completed" => TransferStatus::Completed,
        "failed" => TransferStatus::Failed,
        "cancelled" => TransferStatus::Cancelled,
        _ => TransferStatus::Pending,
    }
}
