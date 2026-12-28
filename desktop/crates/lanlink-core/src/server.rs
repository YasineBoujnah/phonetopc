use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as HyperAutoBuilder;
use hyper_util::service::TowerToHyperService;
use lanlink_protocol::frame::{BinaryFrame, FrameType};
use lanlink_protocol::{
    now_ms, ClipboardSnapshot, CreateMessageRequest, Envelope, HealthResponse, MessageItem,
    PairRequest, PairResponse, PairedDevice, ServerInfo, SetClipboardRequest,
    TransferInitRequest, TransferRecord, WsPayload, MAX_CHUNK_SIZE, MAX_MESSAGE_BYTES,
    PROTOCOL_VERSION,
};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, oneshot};
use tokio_rustls::TlsAcceptor;
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

use crate::clipboard::ClipboardProvider;
use crate::error::{CoreError, CoreResult};
use crate::pairing::PairingManager;
use crate::storage::Storage;
use crate::tls::TlsIdentity;
use crate::transfer::TransferManager;

#[derive(Clone)]
pub struct AppState {
    pub device_id: String,
    pub device_name: String,
    pub port: u16,
    pub tls_identity: Option<TlsIdentity>,
    pub storage: Storage,
    pub pairing: PairingManager,
    pub transfers: TransferManager,
    pub clipboard: Arc<dyn ClipboardProvider>,
    pub events: broadcast::Sender<Envelope>,
}

impl AppState {
    pub fn broadcast(&self, sender_device_id: Option<String>, payload: WsPayload) {
        let env = Envelope::new(sender_device_id, payload);
        let _ = self.events.send(env);
    }

    pub fn cert_fingerprint(&self) -> Option<String> {
        self.tls_identity
            .as_ref()
            .map(|t| t.fingerprint_sha256.clone())
    }

    pub fn server_info(&self) -> ServerInfo {
        let mut hints = vec![format!("http://127.0.0.1:{}", self.port)];
        if let Some(ip) = detect_local_ipv4() {
            let scheme = if self.tls_identity.is_some() {
                "https"
            } else {
                "http"
            };
            hints.push(format!("{scheme}://{ip}:{}", self.port));
        }
        ServerInfo {
            protocol_version: PROTOCOL_VERSION,
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            os: std::env::consts::OS.to_string(),
            port: self.port,
            tls_enabled: self.tls_identity.is_some(),
            cert_fingerprint_sha256: self.cert_fingerprint(),
            transport_hints: hints,
        }
    }

    pub fn post_desktop_message(&self, body: String, kind: lanlink_protocol::MessageKind) -> CoreResult<MessageItem> {
        if body.trim().is_empty() {
            return Err(CoreError::BadRequest("message body cannot be empty".into()));
        }
        let msg = MessageItem {
            id: Uuid::new_v4().to_string(),
            sender_device_id: self.device_id.clone(),
            sender_name: self.device_name.clone(),
            kind,
            body,
            created_at_ms: now_ms(),
        };
        self.storage.insert_message(&msg)?;
        self.broadcast(
            Some(self.device_id.clone()),
            WsPayload::MessageCreated {
                message: msg.clone(),
            },
        );
        Ok(msg)
    }

    pub fn push_desktop_clipboard(&self, text: String) -> CoreResult<ClipboardSnapshot> {
        self.clipboard.write_text(&text)?;
        let snap = ClipboardSnapshot {
            text,
            updated_at_ms: now_ms(),
            source_device_id: self.device_id.clone(),
            source_name: self.device_name.clone(),
        };
        self.storage.save_clipboard(&snap)?;
        self.broadcast(
            Some(self.device_id.clone()),
            WsPayload::ClipboardUpdated {
                clipboard: snap.clone(),
            },
        );
        Ok(snap)
    }

    pub fn share_desktop_file(&self, path: &std::path::Path) -> CoreResult<TransferRecord> {
        let rec = self.transfers.stage_local_file(path, &self.device_id)?;
        self.broadcast(
            Some(self.device_id.clone()),
            WsPayload::TransferUpdated {
                transfer: rec.clone(),
            },
        );
        Ok(rec)
    }
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/info", get(info))
        .route("/api/v1/pair", post(pair))
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/devices/{device_id}", delete(revoke_device))
        .route("/api/v1/messages", get(list_messages).post(create_message))
        .route("/api/v1/clipboard", get(get_clipboard).post(set_clipboard))
        .route("/api/v1/transfers", get(list_transfers))
        .route("/api/v1/transfers/init", post(init_transfer))
        .route(
            "/api/v1/transfers/{transfer_id}/chunks/{index}",
            put(upload_chunk).get(download_chunk),
        )
        .route(
            "/api/v1/transfers/{transfer_id}/complete",
            post(complete_transfer),
        )
        .route(
            "/api/v1/transfers/{transfer_id}/cancel",
            post(cancel_transfer),
        )
        .route("/api/v1/transfers/{transfer_id}/file", get(download_file))
        .route("/ws", get(ws_handler))
        .layer(DefaultBodyLimit::max(MAX_CHUNK_SIZE as usize + 1024))
        .layer(cors)
        .with_state(state)
}

pub struct ServerHandle {
    pub local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<tokio::task::JoinHandle<()>>,
}

impl ServerHandle {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.await;
        }
    }
}

pub async fn spawn_server(bind_addr: SocketAddr, state: AppState) -> CoreResult<ServerHandle> {
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let router = build_router(state.clone());
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

    let tls_config = state.tls_identity.as_ref().map(|t| t.rustls_config.clone());

    let join_handle = tokio::spawn(async move {
        if let Some(rustls_cfg) = tls_config {
            let acceptor = TlsAcceptor::from(rustls_cfg);
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        let Ok((stream, _peer)) = res else { break; };
                        let acceptor = acceptor.clone();
                        let svc = TowerToHyperService::new(router.clone());
                        tokio::spawn(async move {
                            match acceptor.accept(stream).await {
                                Ok(tls_stream) => {
                                    let io = TokioIo::new(tls_stream);
                                    let builder = HyperAutoBuilder::new(TokioExecutor::new());
                                    if let Err(err) = builder.serve_connection_with_upgrades(io, svc).await {
                                        tracing::debug!("tls connection closed: {err}");
                                    }
                                }
                                Err(err) => {
                                    tracing::debug!("tls handshake failed: {err}");
                                }
                            }
                        });
                    }
                }
            }
        } else {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        }
    });

    Ok(ServerHandle {
        local_addr,
        shutdown_tx: Some(shutdown_tx),
        join_handle: Some(join_handle),
    })
}

fn extract_bearer(headers: &HeaderMap, query_token: Option<&str>) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    query_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn require_auth(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> CoreResult<PairedDevice> {
    let token = extract_bearer(headers, query_token)
        .ok_or_else(|| CoreError::Unauthorized("missing bearer token".into()))?;
    state
        .storage
        .authenticate_token(&token)?
        .ok_or_else(|| CoreError::Unauthorized("invalid or revoked token".into()))
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        protocol_version: PROTOCOL_VERSION,
    })
}

async fn info(State(state): State<AppState>) -> Json<ServerInfo> {
    Json(state.server_info())
}

async fn pair(
    State(state): State<AppState>,
    Json(req): Json<PairRequest>,
) -> CoreResult<Json<PairResponse>> {
    if req.protocol_version != PROTOCOL_VERSION {
        return Err(CoreError::BadRequest(format!(
            "unsupported protocol_version {}; expected {PROTOCOL_VERSION}",
            req.protocol_version
        )));
    }
    if req.device_id.trim().is_empty() || req.device_name.trim().is_empty() {
        return Err(CoreError::BadRequest(
            "device_id and device_name are required".into(),
        ));
    }

    state
        .pairing
        .verify_and_consume(&req.pin, req.pairing_secret.as_deref())?;

    let token = format!(
        "llk_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    state.storage.upsert_paired_device(
        req.device_id.trim(),
        req.device_name.trim(),
        req.platform.trim(),
        &token,
    )?;

    Ok(Json(PairResponse {
        protocol_version: PROTOCOL_VERSION,
        token,
        server_device_id: state.device_id.clone(),
        server_device_name: state.device_name.clone(),
        cert_fingerprint_sha256: state.cert_fingerprint(),
        expires_at_ms: None,
    }))
}

async fn list_devices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> CoreResult<Json<Vec<PairedDevice>>> {
    let _ = require_auth(&state, &headers, None)?;
    Ok(Json(state.storage.list_devices()?))
}

async fn revoke_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(device_id): AxumPath<String>,
) -> CoreResult<StatusCode> {
    let _ = require_auth(&state, &headers, None)?;
    if state.storage.revoke_device(&device_id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(CoreError::NotFound(format!("device {device_id} not found")))
    }
}

#[derive(Debug, Deserialize)]
struct MessagesQuery {
    since_id: Option<String>,
    limit: Option<usize>,
}

async fn list_messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<MessagesQuery>,
) -> CoreResult<Json<Vec<MessageItem>>> {
    let _ = require_auth(&state, &headers, None)?;
    let msgs = state
        .storage
        .list_messages(query.since_id.as_deref(), query.limit.unwrap_or(100))?;
    Ok(Json(msgs))
}

async fn create_message(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateMessageRequest>,
) -> CoreResult<(StatusCode, Json<MessageItem>)> {
    let device = require_auth(&state, &headers, None)?;
    if req.body.trim().is_empty() {
        return Err(CoreError::BadRequest("message body cannot be empty".into()));
    }
    if req.body.len() > MAX_MESSAGE_BYTES {
        return Err(CoreError::BadRequest("message exceeds 1 MiB limit".into()));
    }
    let msg = MessageItem {
        id: Uuid::new_v4().to_string(),
        sender_device_id: device.device_id.clone(),
        sender_name: req.sender_name.unwrap_or(device.device_name),
        kind: req.kind,
        body: req.body,
        created_at_ms: now_ms(),
    };
    state.storage.insert_message(&msg)?;
    state.broadcast(
        Some(device.device_id),
        WsPayload::MessageCreated {
            message: msg.clone(),
        },
    );
    Ok((StatusCode::CREATED, Json(msg)))
}

async fn get_clipboard(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> CoreResult<Json<ClipboardSnapshot>> {
    let _ = require_auth(&state, &headers, None)?;
    // Prefer live system clipboard if available and non-empty.
    if let Ok(Some(live)) = state.clipboard.read_text() {
        let latest = state.storage.latest_clipboard()?;
        if latest.as_ref().map(|s| s.text.as_str()) != Some(live.as_str()) {
            let snap = ClipboardSnapshot {
                text: live,
                updated_at_ms: now_ms(),
                source_device_id: state.device_id.clone(),
                source_name: state.device_name.clone(),
            };
            let _ = state.storage.save_clipboard(&snap);
            return Ok(Json(snap));
        }
        if let Some(s) = latest {
            return Ok(Json(s));
        }
    }
    let snap = state.storage.latest_clipboard()?.unwrap_or(ClipboardSnapshot {
        text: String::new(),
        updated_at_ms: 0,
        source_device_id: state.device_id.clone(),
        source_name: state.device_name.clone(),
    });
    Ok(Json(snap))
}

async fn set_clipboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SetClipboardRequest>,
) -> CoreResult<Json<ClipboardSnapshot>> {
    let device = require_auth(&state, &headers, None)?;
    if req.text.len() > MAX_MESSAGE_BYTES {
        return Err(CoreError::BadRequest("clipboard exceeds 1 MiB limit".into()));
    }
    state.clipboard.write_text(&req.text)?;
    let snap = ClipboardSnapshot {
        text: req.text,
        updated_at_ms: now_ms(),
        source_device_id: device.device_id.clone(),
        source_name: req.source_name.unwrap_or(device.device_name),
    };
    state.storage.save_clipboard(&snap)?;
    state.broadcast(
        Some(device.device_id),
        WsPayload::ClipboardUpdated {
            clipboard: snap.clone(),
        },
    );
    Ok(Json(snap))
}

async fn list_transfers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> CoreResult<Json<Vec<TransferRecord>>> {
    let _ = require_auth(&state, &headers, None)?;
    Ok(Json(state.storage.list_transfers()?))
}

async fn init_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TransferInitRequest>,
) -> CoreResult<impl IntoResponse> {
    let device = require_auth(&state, &headers, None)?;
    if req.protocol_version != PROTOCOL_VERSION {
        return Err(CoreError::BadRequest(format!(
            "unsupported protocol_version {}; expected {PROTOCOL_VERSION}",
            req.protocol_version
        )));
    }
    let res = state.transfers.init_transfer(&device.device_id, req)?;
    state.broadcast(
        Some(device.device_id),
        WsPayload::TransferUpdated {
            transfer: res.transfer.clone(),
        },
    );
    Ok((StatusCode::CREATED, Json(res)))
}

async fn upload_chunk(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((transfer_id, index)): AxumPath<(String, u32)>,
    body: Bytes,
) -> CoreResult<impl IntoResponse> {
    let device = require_auth(&state, &headers, None)?;
    let expected_sha = headers
        .get("x-chunk-sha256")
        .and_then(|v| v.to_str().ok());
    let (ack, updated) = state
        .transfers
        .write_chunk(&transfer_id, index, &body, expected_sha)?;
    state.broadcast(
        Some(device.device_id.clone()),
        WsPayload::TransferChunkAck {
            transfer_id: ack.transfer_id.clone(),
            chunk_index: ack.chunk_index,
            received_bytes: ack.bytes_transferred,
        },
    );
    state.broadcast(
        Some(device.device_id),
        WsPayload::TransferUpdated { transfer: updated },
    );
    Ok(Json(ack))
}

async fn download_chunk(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((transfer_id, index)): AxumPath<(String, u32)>,
) -> CoreResult<Response> {
    let _ = require_auth(&state, &headers, None)?;
    let data = state.transfers.read_chunk(&transfer_id, index)?;
    let sha = lanlink_protocol::sha256_hex(&data);
    let mut resp = Response::new(Body::from(data));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Ok(hv) = HeaderValue::from_str(&sha) {
        resp.headers_mut().insert("x-chunk-sha256", hv);
    }
    Ok(resp)
}

async fn complete_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(transfer_id): AxumPath<String>,
) -> CoreResult<Json<TransferRecord>> {
    let device = require_auth(&state, &headers, None)?;
    let rec = state.transfers.complete_transfer(&transfer_id)?;
    state.broadcast(
        Some(device.device_id),
        WsPayload::TransferUpdated {
            transfer: rec.clone(),
        },
    );
    Ok(Json(rec))
}

async fn cancel_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(transfer_id): AxumPath<String>,
) -> CoreResult<Json<TransferRecord>> {
    let device = require_auth(&state, &headers, None)?;
    let rec = state.transfers.cancel_transfer(&transfer_id)?;
    state.broadcast(
        Some(device.device_id),
        WsPayload::TransferUpdated {
            transfer: rec.clone(),
        },
    );
    Ok(Json(rec))
}

async fn download_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(transfer_id): AxumPath<String>,
) -> CoreResult<Response> {
    let _ = require_auth(&state, &headers, None)?;
    let record = state
        .storage
        .get_transfer(&transfer_id)?
        .ok_or_else(|| CoreError::NotFound(format!("transfer {transfer_id} not found")))?;
    let path = record
        .saved_path
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| CoreError::Conflict("file not yet available".into()))?;
    let bytes = tokio::fs::read(&path).await?;
    let total = bytes.len() as u64;

    if let Some(range_hdr) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_hdr, total) {
            let slice = bytes[start as usize..=end as usize].to_vec();
            let mut resp = Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .body(Body::from(slice))
                .map_err(|e| CoreError::Internal(e.to_string()))?;
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            );
            resp.headers_mut()
                .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(hv) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
                resp.headers_mut().insert(header::CONTENT_RANGE, hv);
            }
            return Ok(resp);
        }
    }

    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(hv) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", record.file_name))
    {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&record.sha256) {
        resp.headers_mut().insert("x-file-sha256", hv);
    }
    Ok(resp)
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    let start = s.trim().parse::<u64>().ok()?;
    let end = if e.trim().is_empty() {
        total - 1
    } else {
        e.trim().parse::<u64>().ok()?.min(total - 1)
    };
    if start <= end && start < total {
        Some((start, end))
    } else {
        None
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> CoreResult<Response> {
    let token_q = query.get("token").map(String::as_str);
    let device = require_auth(&state, &headers, token_q)?;
    Ok(ws.on_upgrade(move |socket| handle_socket(socket, state, device)))
}

async fn handle_socket(socket: WebSocket, state: AppState, device: PairedDevice) {
    let (mut sender, mut receiver) = socket.split();
    let mut events_rx = state.events.subscribe();

    let hello = Envelope::new(
        Some(state.device_id.clone()),
        WsPayload::Hello {
            device_id: state.device_id.clone(),
            device_name: state.device_name.clone(),
            transport: if state.tls_identity.is_some() {
                lanlink_protocol::TransportMode::Wifi
            } else {
                lanlink_protocol::TransportMode::Usb
            },
        },
    );
    if let Ok(json) = serde_json::to_string(&hello) {
        let _ = sender.send(WsMessage::Text(json.into())).await;
    }

    loop {
        tokio::select! {
            evt = events_rx.recv() => {
                match evt {
                    Ok(env) => {
                        if let Ok(json) = serde_json::to_string(&env) {
                            if sender.send(WsMessage::Text(json.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = receiver.next() => {
                let Some(Ok(msg)) = incoming else { break; };
                match msg {
                    WsMessage::Text(text) => {
                        if let Ok(env) = serde_json::from_str::<Envelope>(&text) {
                            match env.payload {
                                WsPayload::Ping { nonce } => {
                                    let pong = Envelope::new(
                                        Some(state.device_id.clone()),
                                        WsPayload::Pong { nonce },
                                    );
                                    if let Ok(raw) = serde_json::to_string(&pong) {
                                        let _ = sender.send(WsMessage::Text(raw.into())).await;
                                    }
                                }
                                WsPayload::MessageCreated { message } => {
                                    let saved = MessageItem {
                                        id: if message.id.is_empty() { Uuid::new_v4().to_string() } else { message.id },
                                        sender_device_id: device.device_id.clone(),
                                        sender_name: device.device_name.clone(),
                                        kind: message.kind,
                                        body: message.body,
                                        created_at_ms: now_ms(),
                                    };
                                    if state.storage.insert_message(&saved).is_ok() {
                                        state.broadcast(
                                            Some(device.device_id.clone()),
                                            WsPayload::MessageCreated { message: saved },
                                        );
                                    }
                                }
                                WsPayload::ClipboardUpdated { clipboard } => {
                                    if state.clipboard.write_text(&clipboard.text).is_ok() {
                                        let snap = ClipboardSnapshot {
                                            text: clipboard.text,
                                            updated_at_ms: now_ms(),
                                            source_device_id: device.device_id.clone(),
                                            source_name: device.device_name.clone(),
                                        };
                                        let _ = state.storage.save_clipboard(&snap);
                                        state.broadcast(
                                            Some(device.device_id.clone()),
                                            WsPayload::ClipboardUpdated { clipboard: snap },
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    WsMessage::Binary(bin) => {
                        match BinaryFrame::decode(&bin) {
                            Ok(frame) if frame.frame_type == FrameType::FileChunk => {
                                let tid = frame.transfer_id.to_string();
                                match state.transfers.write_chunk(&tid, frame.chunk_index, &frame.payload, None) {
                                    Ok((ack, updated)) => {
                                        let ack_frame = BinaryFrame {
                                            frame_type: FrameType::FileChunkAck,
                                            flags: frame.flags,
                                            transfer_id: frame.transfer_id,
                                            chunk_index: frame.chunk_index,
                                            total_chunks: ack.total_chunks,
                                            payload: ack.bytes_transferred.to_be_bytes().to_vec(),
                                        };
                                        let _ = sender.send(WsMessage::Binary(ack_frame.encode().into())).await;
                                        state.broadcast(
                                            Some(device.device_id.clone()),
                                            WsPayload::TransferUpdated { transfer: updated },
                                        );
                                    }
                                    Err(err) => {
                                        let env = Envelope::new(
                                            Some(state.device_id.clone()),
                                            WsPayload::Error {
                                                code: "chunk_error".into(),
                                                message: err.to_string(),
                                            },
                                        );
                                        if let Ok(raw) = serde_json::to_string(&env) {
                                            let _ = sender.send(WsMessage::Text(raw.into())).await;
                                        }
                                    }
                                }
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let env = Envelope::new(
                                    Some(state.device_id.clone()),
                                    WsPayload::Error {
                                        code: "invalid_frame".into(),
                                        message: err.to_string(),
                                    },
                                );
                                if let Ok(raw) = serde_json::to_string(&env) {
                                    let _ = sender.send(WsMessage::Text(raw.into())).await;
                                }
                            }
                        }
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
}

/// Best-effort LAN IPv4 discovery without sending packets.
pub fn detect_local_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let addr = sock.local_addr().ok()?;
    match addr.ip() {
        std::net::IpAddr::V4(v4) if !v4.is_loopback() => Some(v4.to_string()),
        _ => None,
    }
}
