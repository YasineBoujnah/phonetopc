#[cfg(feature = "gui")]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lanlink_core::clipboard::ClipboardProvider;
#[cfg(not(feature = "desktop-clipboard"))]
use lanlink_core::clipboard::MemoryClipboard;
use lanlink_core::server::detect_local_ipv4;
#[cfg(feature = "gui")]
use lanlink_core::start_server;
use lanlink_core::{default_data_dir, default_device_name, RunningServer, ServerConfig};
#[cfg(feature = "gui")]
use lanlink_protocol::{MessageKind, TransferStatus};
use lanlink_protocol::{MessageItem, PairedDevice, TransferRecord, TransportMode, DEFAULT_PORT};
use qrcode::QrCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub width: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn from_uri(uri: &str) -> Option<Self> {
        let code = QrCode::new(uri.as_bytes()).ok()?;
        let width = code.width();
        let modules = code
            .to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect();
        Some(Self { width, modules })
    }
}

pub struct DashboardSnapshot {
    pub pin: String,
    pub qr_uri: String,
    pub fingerprint: Option<String>,
    pub mode: TransportMode,
    pub devices: Vec<PairedDevice>,
    pub messages: Vec<MessageItem>,
    pub transfers: Vec<TransferRecord>,
    pub clipboard_text: String,
}

pub fn capture_snapshot(server: &RunningServer, mode: TransportMode) -> DashboardSnapshot {
    let session = server
        .state
        .pairing
        .current_session()
        .ok()
        .flatten()
        .or_else(|| server.state.pairing.generate_session().ok());
    let host = if mode == TransportMode::Usb {
        "127.0.0.1".to_string()
    } else {
        detect_local_ipv4().unwrap_or_else(|| "127.0.0.1".to_string())
    };
    let (pin, qr_uri) = match session {
        Some(s) => {
            let uri = s
                .to_qr_payload(
                    &host,
                    server.state.port,
                    server.state.cert_fingerprint(),
                    mode,
                )
                .to_uri();
            (s.pin, uri)
        }
        None => ("------".into(), String::new()),
    };
    DashboardSnapshot {
        pin,
        qr_uri,
        fingerprint: server.state.cert_fingerprint(),
        mode,
        devices: server.state.storage.list_devices().unwrap_or_default(),
        messages: server.state.storage.list_messages(None, 200).unwrap_or_default(),
        transfers: server.state.storage.list_transfers().unwrap_or_default(),
        clipboard_text: server
            .state
            .storage
            .latest_clipboard()
            .ok()
            .flatten()
            .map(|c| c.text)
            .unwrap_or_default(),
    }
}

pub fn default_config(usb_mode: bool) -> ServerConfig {
    let data_dir = default_data_dir();
    ServerConfig {
        bind_ip: if usb_mode { "127.0.0.1".into() } else { "0.0.0.0".into() },
        port: DEFAULT_PORT,
        device_name: default_device_name(),
        downloads_dir: data_dir.join("downloads"),
        data_dir,
        enable_tls: !usb_mode,
        enable_mdns: !usb_mode,
        pairing_ttl_ms: lanlink_protocol::PAIRING_TTL_MS,
    }
}

pub fn create_clipboard() -> Arc<dyn ClipboardProvider> {
    #[cfg(feature = "desktop-clipboard")]
    {
        lanlink_core::clipboard::ArboardClipboard::try_or_memory()
    }
    #[cfg(not(feature = "desktop-clipboard"))]
    {
        Arc::new(MemoryClipboard::new())
    }
}

#[cfg(feature = "gui")]
mod gui_app {
    use super::*;
    use eframe::egui;

    fn open_file_in_os(path: &Path) -> std::io::Result<()> {
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd")
                .args(["/C", "start", ""])
                .arg(path)
                .spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(path).spawn()?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open").arg(path).spawn()?;
        }
        Ok(())
    }

    fn open_folder_in_os(path: &Path) -> std::io::Result<()> {
        let dir = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("explorer").arg(dir).spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(dir).spawn()?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open").arg(dir).spawn()?;
        }
        Ok(())
    }

    pub struct LanLinkDesktopApp {
        rt: tokio::runtime::Runtime,
        server: RunningServer,
        mode: TransportMode,
        message_draft: String,
        clipboard_draft: String,
        share_path_draft: String,
        status_line: String,
        active_tab: Tab,
    }

    #[derive(PartialEq, Eq)]
    enum Tab {
        Pair,
        Feed,
        Transfers,
        Clipboard,
    }

    impl LanLinkDesktopApp {
        pub fn new(usb_mode: bool) -> anyhow::Result<Self> {
            let rt = tokio::runtime::Runtime::new()?;
            let cfg = default_config(usb_mode);
            let server = rt.block_on(start_server(cfg, Some(create_clipboard())))?;
            let _ = server.state.pairing.generate_session();
            Ok(Self {
                rt,
                server,
                mode: if usb_mode {
                    TransportMode::Usb
                } else {
                    TransportMode::Wifi
                },
                message_draft: String::new(),
                clipboard_draft: String::new(),
                share_path_draft: String::new(),
                status_line: "Server running".into(),
                active_tab: Tab::Pair,
            })
        }
    }

    impl eframe::App for LanLinkDesktopApp {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            let snap = capture_snapshot(&self.server, self.mode);
            egui::TopBottomPanel::top("header").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("LANLink Desktop");
                    ui.separator();
                    let mode_label = match self.mode {
                        TransportMode::Usb => "USB Loopback (127.0.0.1)",
                        _ => "Wi-Fi (TLS + mDNS)",
                    };
                    ui.label(mode_label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("PIN: {}", snap.pin));
                    });
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.active_tab, Tab::Pair, "Pair & Devices");
                    ui.selectable_value(&mut self.active_tab, Tab::Feed, "Feed");
                    ui.selectable_value(&mut self.active_tab, Tab::Transfers, "Transfers");
                    ui.selectable_value(&mut self.active_tab, Tab::Clipboard, "Clipboard");
                });
            });

            egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
                ui.label(&self.status_line);
            });

            egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
                Tab::Pair => {
                    ui.heading(format!("Pairing PIN: {}", snap.pin));
                    if let Some(fp) = &snap.fingerprint {
                        ui.monospace(format!("TLS SHA-256: {fp}"));
                    }
                    if ui.button("Rotate PIN & QR").clicked() {
                        match self.server.state.pairing.generate_session() {
                            Ok(s) => self.status_line = format!("New pairing PIN: {}", s.pin),
                            Err(e) => self.status_line = format!("Error: {e}"),
                        }
                    }
                    if let Some(qr) = QrMatrix::from_uri(&snap.qr_uri) {
                        let cell = 4.0;
                        let size = qr.width as f32 * cell;
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(size, size),
                            egui::Sense::hover(),
                        );
                        let painter = ui.painter();
                        painter.rect_filled(rect, 2.0, egui::Color32::WHITE);
                        for y in 0..qr.width {
                            for x in 0..qr.width {
                                if qr.modules[y * qr.width + x] {
                                    let min = egui::pos2(
                                        rect.left() + x as f32 * cell,
                                        rect.top() + y as f32 * cell,
                                    );
                                    painter.rect_filled(
                                        egui::Rect::from_min_size(min, egui::vec2(cell, cell)),
                                        0.0,
                                        egui::Color32::BLACK,
                                    );
                                }
                            }
                        }
                    }
                    ui.monospace(&snap.qr_uri);
                    ui.separator();
                    ui.heading("Paired Devices");
                    for dev in snap.devices {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} ({})", dev.device_name, dev.platform));
                            if ui.button("Revoke").clicked() {
                                let _ = self.server.state.storage.revoke_device(&dev.device_id);
                                self.status_line = format!("Revoked {}", dev.device_name);
                            }
                        });
                    }
                }
                Tab::Feed => {
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.message_draft);
                        if ui.button("Send Note").clicked() && !self.message_draft.trim().is_empty() {
                            let body = std::mem::take(&mut self.message_draft);
                            match self.server.state.post_desktop_message(body, MessageKind::Note) {
                                Ok(_) => self.status_line = "Message sent".into(),
                                Err(e) => self.status_line = format!("Send failed: {e}"),
                            }
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for m in snap.messages.iter().rev() {
                            ui.group(|ui| {
                                ui.strong(&m.sender_name);
                                ui.label(&m.body);
                            });
                        }
                    });
                }
                Tab::Transfers => {
                    let downloads_dir = self.server.state.transfers.downloads_dir().to_path_buf();
                    ui.horizontal(|ui| {
                        ui.label("Share file path:");
                        ui.text_edit_singleline(&mut self.share_path_draft);
                        if ui.button("Stage File").clicked() {
                            let path = PathBuf::from(self.share_path_draft.trim());
                            match self.server.state.share_desktop_file(&path) {
                                Ok(rec) => {
                                    self.status_line = format!("Staged {}", rec.file_name);
                                    self.share_path_draft.clear();
                                }
                                Err(e) => self.status_line = format!("Stage failed: {e}"),
                            }
                        }
                        if ui.button("Open Downloads Folder").clicked() {
                            match open_folder_in_os(&downloads_dir) {
                                Ok(_) => {
                                    self.status_line =
                                        format!("Opened {}", downloads_dir.display());
                                }
                                Err(e) => {
                                    self.status_line = format!("Failed to open folder: {e}");
                                }
                            }
                        }
                    });
                    ui.small(format!("Downloads folder: {}", downloads_dir.display()));
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for tr in snap.transfers {
                            let pct = if tr.file_size == 0 {
                                1.0
                            } else {
                                (tr.bytes_transferred as f32 / tr.file_size as f32).clamp(0.0, 1.0)
                            };
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(&tr.file_name);
                                    ui.label(format!("{:?}", tr.status));
                                });
                                ui.add(egui::ProgressBar::new(pct).show_percentage());
                                if let Some(sha) = &tr.verified_sha256 {
                                    ui.small(format!(
                                        "SHA-256 verified: {}...",
                                        &sha[..sha.len().min(16)]
                                    ));
                                }
                                if let Some(saved) = &tr.saved_path {
                                    let saved_path = PathBuf::from(saved);
                                    ui.small(format!("Saved: {saved}"));
                                    if tr.status == TransferStatus::Completed {
                                        ui.horizontal(|ui| {
                                            if ui.button("Open File").clicked() {
                                                match open_file_in_os(&saved_path) {
                                                    Ok(_) => {
                                                        self.status_line =
                                                            format!("Opened {}", tr.file_name);
                                                    }
                                                    Err(e) => {
                                                        self.status_line =
                                                            format!("Failed to open file: {e}");
                                                    }
                                                }
                                            }
                                            if ui.button("Open Folder").clicked() {
                                                match open_folder_in_os(&saved_path) {
                                                    Ok(_) => {
                                                        self.status_line = format!(
                                                            "Opened folder for {}",
                                                            tr.file_name
                                                        );
                                                    }
                                                    Err(e) => {
                                                        self.status_line = format!(
                                                            "Failed to open folder: {e}"
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                            });
                        }
                    });
                }
                Tab::Clipboard => {
                    ui.label("Latest synced clipboard:");
                    ui.monospace(&snap.clipboard_text);
                    ui.separator();
                    ui.text_edit_multiline(&mut self.clipboard_draft);
                    if ui.button("Push to Connected Phone").clicked() {
                        let text = std::mem::take(&mut self.clipboard_draft);
                        match self.server.state.push_desktop_clipboard(text) {
                            Ok(_) => self.status_line = "Clipboard pushed".into(),
                            Err(e) => self.status_line = format!("Clipboard error: {e}"),
                        }
                    }
                }
            });

            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    pub fn run(usb_mode: bool) -> anyhow::Result<()> {
        let app = LanLinkDesktopApp::new(usb_mode)?;
        let options = eframe::NativeOptions::default();
        eframe::run_native(
            "LANLink Desktop",
            options,
            Box::new(|_cc| Ok(Box::new(app))),
        )
        .map_err(|e| anyhow::anyhow!("eframe error: {e}"))
    }
}

#[cfg(feature = "tray")]
#[allow(dead_code)]
pub mod tray {
    pub fn tray_available() -> bool {
        true
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();
    let usb_mode = std::env::args().any(|a| a == "--usb");

    #[cfg(feature = "gui")]
    {
        return gui_app::run(usb_mode);
    }

    #[cfg(not(feature = "gui"))]
    {
        let _ = usb_mode;
        println!(
            "lanlink-desktop built without the `gui` feature (headless mode).\n\
             Run the CLI daemon with: cargo run -p lanlink-cli -- serve --mode wifi\n\
             Or build the desktop GUI with: cargo run -p lanlink-ui --features gui,tray"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_encodes_pairing_uri() {
        let mat = QrMatrix::from_uri("lanlink://pair?v=1&host=127.0.0.1&port=53317&pin=123456&mode=usb")
            .expect("qr matrix");
        assert!(mat.width >= 21);
        assert_eq!(mat.modules.len(), mat.width * mat.width);
    }
}
