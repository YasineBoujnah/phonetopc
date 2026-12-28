use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use lanlink_core::clipboard::{ClipboardProvider, MemoryClipboard};
use lanlink_core::server::detect_local_ipv4;
use lanlink_core::{default_data_dir, default_device_name, start_server, ServerConfig};
use lanlink_protocol::{MessageKind, TransportMode, DEFAULT_PORT};
use qrcode::render::unicode;
use qrcode::QrCode;

#[derive(Debug, Parser)]
#[command(name = "lanlink", version, about = "LANLink desktop server & USB/Wi-Fi transfer CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the LANLink HTTP/WebSocket server (Wi-Fi TLS or USB plaintext loopback).
    Serve {
        /// Mode preset: wifi (TLS + mDNS on 0.0.0.0) or usb (plaintext on 127.0.0.1).
        #[arg(long, default_value = "wifi")]
        mode: String,
        #[arg(long)]
        bind: Option<String>,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        data_dir: Option<PathBuf>,
        #[arg(long)]
        downloads_dir: Option<PathBuf>,
        /// Override: disable mDNS advertisement even in wifi mode.
        #[arg(long)]
        no_mdns: bool,
        /// Override: disable TLS even in wifi mode (e.g., behind local dev proxy).
        #[arg(long)]
        no_tls: bool,
        /// Also run `adb reverse tcp:<port> tcp:<port>` automatically on startup.
        #[arg(long)]
        adb_reverse: bool,
        /// Stage a local file on startup so paired phones can download it immediately.
        #[arg(long)]
        share: Vec<PathBuf>,
    },
    /// Configure USB port forwarding via `adb reverse`.
    Usb {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        /// Use `adb forward` instead of `adb reverse`.
        #[arg(long)]
        forward: bool,
    },
    /// Inspect local LANLink status & staged downloads directory.
    Status {
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
}

fn default_clipboard() -> Arc<dyn ClipboardProvider> {
    #[cfg(feature = "desktop-clipboard")]
    {
        lanlink_core::clipboard::ArboardClipboard::try_or_memory()
    }
    #[cfg(not(feature = "desktop-clipboard"))]
    {
        Arc::new(MemoryClipboard::new())
    }
}

fn run_adb_tunnel(port: u16, forward: bool) -> Result<()> {
    let verb = if forward { "forward" } else { "reverse" };
    let spec = format!("tcp:{port}");
    let output = Command::new("adb")
        .args([verb, &spec, &spec])
        .output()?;
    if output.status.success() {
        println!(
            "ADB {verb} active: {spec} -> {spec} (phone connects to http://127.0.0.1:{port})"
        );
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("adb {verb} failed: {}", stderr.trim());
    }
    Ok(())
}

fn print_qr(uri: &str) {
    if let Ok(code) = QrCode::new(uri.as_bytes()) {
        let rendered = code
            .render::<unicode::Dense1x2>()
            .dark_color(unicode::Dense1x2::Light)
            .light_color(unicode::Dense1x2::Dark)
            .build();
        println!("{rendered}");
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "lanlink=info,tower_http=info".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Usb { port, forward } => {
            run_adb_tunnel(port, forward)?;
        }
        Commands::Status { data_dir } => {
            let dir = data_dir.unwrap_or_else(default_data_dir);
            println!("Data dir: {}", dir.display());
            println!("DB path:  {}", dir.join("lanlink.db").display());
            println!("Local IP: {}", detect_local_ipv4().unwrap_or_else(|| "unavailable".into()));
            let out = Command::new("adb").arg("devices").output();
            match out {
                Ok(o) => print!("ADB devices:\n{}", String::from_utf8_lossy(&o.stdout)),
                Err(_) => println!("ADB: not installed in PATH"),
            }
        }
        Commands::Serve {
            mode,
            bind,
            port,
            name,
            data_dir,
            downloads_dir,
            no_mdns,
            no_tls,
            adb_reverse,
            share,
        } => {
            let is_usb = mode.eq_ignore_ascii_case("usb");
            let data = data_dir.unwrap_or_else(default_data_dir);
            let downloads = downloads_dir.unwrap_or_else(|| data.join("downloads"));
            let cfg = ServerConfig {
                bind_ip: bind.unwrap_or_else(|| {
                    if is_usb {
                        "127.0.0.1".into()
                    } else {
                        "0.0.0.0".into()
                    }
                }),
                port,
                device_name: name.unwrap_or_else(default_device_name),
                data_dir: data,
                downloads_dir: downloads,
                enable_tls: !is_usb && !no_tls,
                enable_mdns: !is_usb && !no_mdns,
                pairing_ttl_ms: lanlink_protocol::PAIRING_TTL_MS,
            };

            if is_usb || adb_reverse {
                if let Err(err) = run_adb_tunnel(port, false) {
                    eprintln!("Warning: {err}");
                }
            }

            let server = start_server(cfg, Some(default_clipboard())).await?;
            let session = server.state.pairing.generate_session()?;
            let host = if is_usb {
                "127.0.0.1".to_string()
            } else {
                detect_local_ipv4().unwrap_or_else(|| "127.0.0.1".to_string())
            };
            let transport_mode = if is_usb {
                TransportMode::Usb
            } else {
                TransportMode::Wifi
            };
            let qr = session.to_qr_payload(
                &host,
                server.state.port,
                server.state.cert_fingerprint(),
                transport_mode,
            );
            let uri = qr.to_uri();

            println!("====================================================");
            println!(" LANLink Server Ready ({})", if is_usb { "USB plaintext loopback" } else { "Wi-Fi mode" });
            println!(" Listen:      {}", server.handle.local_addr);
            println!(" Device ID:   {}", server.state.device_id);
            println!(" Pairing PIN: {}", session.pin);
            if let Some(fp) = server.state.cert_fingerprint() {
                println!(" TLS SHA-256: {fp}");
            }
            println!(" Downloads:   {}", server.state.transfers.downloads_dir().display());
            println!(" QR URI:      {uri}");
            println!("====================================================");
            print_qr(&uri);

            for path in share {
                match server.state.share_desktop_file(&path) {
                    Ok(rec) => println!("Staged download: {} ({} bytes, id={})", rec.file_name, rec.file_size, rec.id),
                    Err(err) => eprintln!("Failed to stage {}: {err}", path.display()),
                }
            }

            let _ = server
                .state
                .post_desktop_message("LANLink server started".into(), MessageKind::Note);

            println!("Press Ctrl+C to stop.");
            tokio::signal::ctrl_c().await?;
            println!("\nShutting down LANLink...");
            server.handle.shutdown().await;
        }
    }

    Ok(())
}
