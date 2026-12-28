//! LANLink desktop core server library.

pub mod clipboard;
pub mod error;
pub mod mdns;
pub mod pairing;
pub mod server;
pub mod storage;
pub mod tls;
pub mod transfer;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clipboard::{ClipboardProvider, MemoryClipboard};
use error::CoreResult;
use lanlink_protocol::{DEFAULT_PORT, PAIRING_TTL_MS};
use mdns::MdnsAdvertiser;
use pairing::PairingManager;
use server::{detect_local_ipv4, spawn_server, AppState, ServerHandle};
use storage::Storage;
use tls::load_or_generate_tls;
use tokio::sync::broadcast;
use transfer::TransferManager;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_ip: String,
    pub port: u16,
    pub device_name: String,
    pub data_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub enable_tls: bool,
    pub enable_mdns: bool,
    pub pairing_ttl_ms: i64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        let base = default_data_dir();
        Self {
            bind_ip: "0.0.0.0".to_string(),
            port: DEFAULT_PORT,
            device_name: default_device_name(),
            downloads_dir: base.join("downloads"),
            data_dir: base,
            enable_tls: false,
            enable_mdns: false,
            pairing_ttl_ms: PAIRING_TTL_MS,
        }
    }
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        PathBuf::from(home).join(".lanlink")
    } else {
        PathBuf::from(".lanlink")
    }
}

pub fn default_device_name() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "LANLink-Desktop".to_string())
}

pub struct RunningServer {
    pub state: AppState,
    pub handle: ServerHandle,
    _mdns: Option<MdnsAdvertiser>,
}

pub fn build_app_state(
    config: &ServerConfig,
    clipboard: Arc<dyn ClipboardProvider>,
) -> CoreResult<AppState> {
    std::fs::create_dir_all(&config.data_dir)?;
    let db_path = config.data_dir.join("lanlink.db");
    let storage = Storage::open(&db_path)?;
    let device_id = storage.get_or_create_device_id()?;
    let transfers = TransferManager::new(storage.clone(), config.downloads_dir.clone())?;
    let pairing = PairingManager::new(config.pairing_ttl_ms);
    let tls_identity = if config.enable_tls {
        let mut sans = Vec::new();
        if let Some(ip) = detect_local_ipv4() {
            sans.push(ip);
        }
        Some(load_or_generate_tls(&config.data_dir.join("tls"), &sans)?)
    } else {
        None
    };
    let (events, _) = broadcast::channel(256);

    Ok(AppState {
        device_id,
        device_name: config.device_name.clone(),
        port: config.port,
        tls_identity,
        storage,
        pairing,
        transfers,
        clipboard,
        events,
    })
}

pub async fn start_server(
    config: ServerConfig,
    clipboard: Option<Arc<dyn ClipboardProvider>>,
) -> CoreResult<RunningServer> {
    let cb = clipboard.unwrap_or_else(|| Arc::new(MemoryClipboard::new()));
    let mut state = build_app_state(&config, cb)?;
    let bind_addr: SocketAddr = format!("{}:{}", config.bind_ip, config.port)
        .parse()
        .map_err(|e| error::CoreError::BadRequest(format!("invalid bind address: {e}")))?;
    let handle = spawn_server(bind_addr, state.clone()).await?;
    state.port = handle.local_addr.port();

    let mdns = if config.enable_mdns {
        match MdnsAdvertiser::start(
            &state.device_id,
            &state.device_name,
            state.port,
            state.tls_identity.is_some(),
            state.cert_fingerprint().as_deref(),
        ) {
            Ok(adv) => Some(adv),
            Err(err) => {
                tracing::warn!("mDNS broadcast disabled: {err}");
                None
            }
        }
    } else {
        None
    };

    Ok(RunningServer {
        state,
        handle,
        _mdns: mdns,
    })
}
