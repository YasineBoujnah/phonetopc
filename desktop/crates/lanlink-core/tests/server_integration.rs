use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use lanlink_core::clipboard::MemoryClipboard;
use lanlink_core::{start_server, ServerConfig};
use lanlink_protocol::frame::{BinaryFrame, FrameType};
use lanlink_protocol::{
    sha256_hex, ChunkUploadAck, ClipboardSnapshot, CreateMessageRequest, Envelope, MessageItem,
    MessageKind, PairRequest, PairResponse, ServerInfo, SetClipboardRequest, TransferDirection,
    TransferInitRequest, TransferInitResponse, TransferRecord, TransferStatus, WsPayload,
    PROTOCOL_VERSION,
};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use uuid::Uuid;

async fn boot_test_server(enable_tls: bool) -> (TempDir, lanlink_core::RunningServer, String) {
    let dir = TempDir::new().unwrap();
    let cfg = ServerConfig {
        bind_ip: "127.0.0.1".into(),
        port: 0,
        device_name: "TestDesktop".into(),
        data_dir: dir.path().join("data"),
        downloads_dir: dir.path().join("downloads"),
        enable_tls,
        enable_mdns: false,
        pairing_ttl_ms: 60_000,
    };
    let srv = start_server(cfg, Some(Arc::new(MemoryClipboard::new())))
        .await
        .unwrap();
    let scheme = if enable_tls { "https" } else { "http" };
    let base = format!("{scheme}://127.0.0.1:{}", srv.handle.local_addr.port());
    (dir, srv, base)
}

async fn pair_client(srv: &lanlink_core::RunningServer, http: &reqwest::Client, base: &str) -> String {
    let session = srv.state.pairing.generate_session().unwrap();
    let resp = http
        .post(format!("{base}/api/v1/pair"))
        .json(&PairRequest {
            protocol_version: PROTOCOL_VERSION,
            pin: session.pin,
            pairing_secret: Some(session.secret),
            device_id: "android-test-1".into(),
            device_name: "Pixel 9".into(),
            platform: "android".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: PairResponse = resp.json().await.unwrap();
    assert!(body.token.starts_with("llk_"));
    body.token
}

#[tokio::test]
async fn pairing_messages_clipboard_and_auth_guards() {
    let (_dir, srv, base) = boot_test_server(false).await;
    let http = reqwest::Client::new();

    // Info works unauthenticated.
    let info: ServerInfo = http
        .get(format!("{base}/api/v1/info"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(info.protocol_version, 1);
    assert!(!info.tls_enabled);

    // Protected route rejects missing token.
    let unauth = http.get(format!("{base}/api/v1/messages")).send().await.unwrap();
    assert_eq!(unauth.status(), 401);

    // Wrong PIN fails.
    let session = srv.state.pairing.generate_session().unwrap();
    let bad_pin = if session.pin == "000000" { "111111" } else { "000000" };
    let bad = http
        .post(format!("{base}/api/v1/pair"))
        .json(&PairRequest {
            protocol_version: 1,
            pin: bad_pin.into(),
            pairing_secret: Some(session.secret.clone()),
            device_id: "android-1".into(),
            device_name: "Phone".into(),
            platform: "android".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 401);

    // Valid PIN pairs and single-use session is consumed.
    let ok_resp = http
        .post(format!("{base}/api/v1/pair"))
        .json(&PairRequest {
            protocol_version: 1,
            pin: session.pin.clone(),
            pairing_secret: Some(session.secret),
            device_id: "android-1".into(),
            device_name: "Phone".into(),
            platform: "android".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), 200);
    let token = ok_resp.json::<PairResponse>().await.unwrap().token;

    // Reusing consumed PIN fails.
    let replay = http
        .post(format!("{base}/api/v1/pair"))
        .json(&PairRequest {
            protocol_version: 1,
            pin: session.pin,
            pairing_secret: None,
            device_id: "android-2".into(),
            device_name: "Other".into(),
            platform: "android".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 401);

    // Messages round trip.
    let created: MessageItem = http
        .post(format!("{base}/api/v1/messages"))
        .bearer_auth(&token)
        .json(&CreateMessageRequest {
            body: "ping note".into(),
            kind: MessageKind::Note,
            sender_name: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(created.body, "ping note");

    let list: Vec<MessageItem> = http
        .get(format!("{base}/api/v1/messages"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list.len(), 1);

    // Clipboard round trip.
    let clip: ClipboardSnapshot = http
        .post(format!("{base}/api/v1/clipboard"))
        .bearer_auth(&token)
        .json(&SetClipboardRequest {
            text: "copied text 123".into(),
            source_name: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(clip.text, "copied text 123");

    let fetched: ClipboardSnapshot = http
        .get(format!("{base}/api/v1/clipboard"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched.text, "copied text 123");

    srv.handle.shutdown().await;
}

#[tokio::test]
async fn chunked_upload_resume_verify_range_download_and_cancel() {
    let (_dir, srv, base) = boot_test_server(false).await;
    let http = reqwest::Client::new();
    let token = pair_client(&srv, &http, &base).await;

    // Create 10 KiB payload across 3 chunks (4096, 4096, 2048).
    let payload: Vec<u8> = (0..10_240).map(|i| (i % 251) as u8).collect();
    let full_sha = sha256_hex(&payload);

    let init: TransferInitResponse = http
        .post(format!("{base}/api/v1/transfers/init"))
        .bearer_auth(&token)
        .json(&TransferInitRequest {
            protocol_version: 1,
            transfer_id: None,
            file_name: "../../report.bin".into(),
            mime_type: Some("application/octet-stream".into()),
            file_size: payload.len() as u64,
            chunk_size: Some(4096),
            sha256: full_sha.clone(),
            direction: TransferDirection::Upload,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(init.transfer.file_name, "report.bin");
    assert_eq!(init.missing_chunks, vec![0, 1, 2]);
    let tid = init.transfer.id.clone();

    // Upload chunk 0.
    let ack0: ChunkUploadAck = http
        .put(format!("{base}/api/v1/transfers/{tid}/chunks/0"))
        .bearer_auth(&token)
        .header("x-chunk-sha256", sha256_hex(&payload[0..4096]))
        .body(payload[0..4096].to_vec())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ack0.completed_chunks, 1);

    // Resume via init with existing transfer_id.
    let resumed: TransferInitResponse = http
        .post(format!("{base}/api/v1/transfers/init"))
        .bearer_auth(&token)
        .json(&TransferInitRequest {
            protocol_version: 1,
            transfer_id: Some(tid.clone()),
            file_name: "report.bin".into(),
            mime_type: None,
            file_size: payload.len() as u64,
            chunk_size: Some(4096),
            sha256: full_sha.clone(),
            direction: TransferDirection::Upload,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(resumed.received_chunks, vec![0]);
    assert_eq!(resumed.missing_chunks, vec![1, 2]);

    // Upload remaining chunks out of order (2 then 1).
    let _ = http
        .put(format!("{base}/api/v1/transfers/{tid}/chunks/2"))
        .bearer_auth(&token)
        .body(payload[8192..].to_vec())
        .send()
        .await
        .unwrap();
    let _ = http
        .put(format!("{base}/api/v1/transfers/{tid}/chunks/1"))
        .bearer_auth(&token)
        .body(payload[4096..8192].to_vec())
        .send()
        .await
        .unwrap();

    // Complete verifies SHA-256.
    let done: TransferRecord = http
        .post(format!("{base}/api/v1/transfers/{tid}/complete"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(done.status, TransferStatus::Completed);
    assert_eq!(done.verified_sha256.as_deref(), Some(full_sha.as_str()));

    // HTTP Range download works.
    let partial = http
        .get(format!("{base}/api/v1/transfers/{tid}/file"))
        .bearer_auth(&token)
        .header("range", "bytes=100-199")
        .send()
        .await
        .unwrap();
    assert_eq!(partial.status(), 206);
    assert_eq!(partial.bytes().await.unwrap().as_ref(), &payload[100..200]);

    // Chunk download works.
    let chunk2 = http
        .get(format!("{base}/api/v1/transfers/{tid}/chunks/2"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(chunk2.as_ref(), &payload[8192..]);

    // Cancel flow works.
    let cancel_init: TransferInitResponse = http
        .post(format!("{base}/api/v1/transfers/init"))
        .bearer_auth(&token)
        .json(&TransferInitRequest {
            protocol_version: 1,
            transfer_id: None,
            file_name: "cancel-me.bin".into(),
            mime_type: None,
            file_size: 4096,
            chunk_size: Some(4096),
            sha256: sha256_hex(&vec![1u8; 4096]),
            direction: TransferDirection::Upload,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let c_resp: TransferRecord = http
        .post(format!(
            "{base}/api/v1/transfers/{}/cancel",
            cancel_init.transfer.id
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(c_resp.status, TransferStatus::Cancelled);

    srv.handle.shutdown().await;
}

#[tokio::test]
async fn websocket_events_and_binary_llk1_chunk_streaming() {
    let (_dir, srv, base) = boot_test_server(false).await;
    let http = reqwest::Client::new();
    let token = pair_client(&srv, &http, &base).await;

    let ws_url = format!(
        "ws://127.0.0.1:{}/ws?token={token}",
        srv.handle.local_addr.port()
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();

    // Expect Hello frame.
    let hello_raw = ws.next().await.unwrap().unwrap().into_text().unwrap();
    let hello: Envelope = serde_json::from_str(&hello_raw).unwrap();
    assert!(matches!(hello.payload, WsPayload::Hello { .. }));

    // Initiate transfer via HTTP, upload chunk via binary LLK1 WS frame.
    let data = vec![42u8; 4096];
    let tid = Uuid::new_v4();
    let _init: TransferInitResponse = http
        .post(format!("{base}/api/v1/transfers/init"))
        .bearer_auth(&token)
        .json(&TransferInitRequest {
            protocol_version: 1,
            transfer_id: Some(tid.to_string()),
            file_name: "ws-chunk.bin".into(),
            mime_type: None,
            file_size: data.len() as u64,
            chunk_size: Some(4096),
            sha256: sha256_hex(&data),
            direction: TransferDirection::Upload,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let frame = BinaryFrame::file_chunk(tid, 0, 1, true, data);
    ws.send(WsMsg::Binary(frame.encode().into())).await.unwrap();

    let mut got_ack = false;
    for _ in 0..8 {
        let msg = ws.next().await.unwrap().unwrap();
        if let WsMsg::Binary(bin) = msg {
            let decoded = BinaryFrame::decode(&bin).unwrap();
            assert_eq!(decoded.frame_type, FrameType::FileChunkAck);
            assert_eq!(decoded.transfer_id, tid);
            assert_eq!(decoded.chunk_index, 0);
            got_ack = true;
            break;
        }
    }
    assert!(got_ack, "expected binary FileChunkAck frame");

    let done: TransferRecord = http
        .post(format!("{base}/api/v1/transfers/{tid}/complete"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(done.status, TransferStatus::Completed);

    srv.handle.shutdown().await;
}

#[tokio::test]
async fn tls_wifi_mode_serves_https_with_cert_fingerprint() {
    let (_dir, srv, base) = boot_test_server(true).await;
    let tls = srv.state.tls_identity.clone().expect("tls enabled");
    assert_eq!(tls.fingerprint_sha256.len(), 64);

    let cert = reqwest::Certificate::from_pem(tls.cert_pem.as_bytes()).unwrap();
    let http = reqwest::Client::builder()
        .add_root_certificate(cert)
        .build()
        .unwrap();

    let info: ServerInfo = http
        .get(format!("{base}/api/v1/info"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(info.tls_enabled);
    assert_eq!(
        info.cert_fingerprint_sha256.as_deref(),
        Some(tls.fingerprint_sha256.as_str())
    );

    srv.handle.shutdown().await;
}
