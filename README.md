# LANLink (`phonetopc`)

A monorepo for transferring files, clipboard text, and short messages/notes between an **Android phone** and a **desktop PC** over either **Wi-Fi (TLS + mDNS)** or **USB cable (ADB port forwarding)**.

---

## Folder Structure

```text
.
├── shared/
│   └── protocol.json                  # Versioned JSON Schema & binary LLK1 frame spec (protocol_version: 1)
├── scripts/
│   ├── usb-connect.sh                 # POSIX helper: adb reverse tcp:53317 tcp:53317
│   └── usb-connect.ps1                # Windows PowerShell helper for ADB USB mode
├── desktop/                           # Rust workspace
│   ├── Cargo.toml
│   └── crates/
│       ├── lanlink-protocol/          # Shared types, LLK1 48-byte binary framing, QR URI codec, SHA-256 helpers
│       ├── lanlink-core/              # axum HTTP/WS server, rcgen/rustls TLS, mDNS, SQLite (WAL), chunked transfers, clipboard
│       ├── lanlink-cli/               # `lanlink` CLI server daemon with terminal QR code & --adb-reverse
│       └── lanlink-ui/                # Lightweight egui/eframe desktop UI + optional system tray feature
└── mobile/                            # Flutter Android app
    ├── android/app/src/main/
    │   ├── AndroidManifest.xml        # Network, Wi-Fi multicast, and media permissions
    │   └── res/xml/network_security_config.xml  # Cleartext restricted solely to 127.0.0.1/localhost
    ├── lib/
    │   ├── main.dart
    │   ├── models/                    # protocol.dart, device.dart, message_item.dart, transfer_task.dart
    │   ├── services/                  # storage_service, transport_service (TLS pin + USB probe), transfer_service, clipboard_service
    │   ├── state/app_controller.dart
    │   └── ui/                        # PairingScreen, FeedScreen, TransfersScreen, ClipboardScreen
    └── test/                          # Protocol, binary frame, and widget smoke tests
```

---

## Protocol & Security Highlights (`protocol_version: 1`)

- **Control & Events:** Versioned JSON envelopes over HTTP REST (`/api/v1/*`) and WebSocket (`/ws?token=<token>`).
- **Binary Chunk Framing (`LLK1`):** Fixed 48-byte big-endian header (`magic`, `version`, `frame_type`, `flags`, `transfer_id` UUID, `chunk_index`, `total_chunks`, `payload_len`, `crc32`, reserved) for WebSocket chunk streaming.
- **Pairing:** Desktop generates a single-use **6-digit PIN** + ephemeral **secret** + `lanlink://pair?...` QR payload URI. Clients exchange it at `POST /api/v1/pair` for a persistent bearer token stored as a SHA-256 hash in SQLite on desktop and in `SharedPreferences` on Android.
- **Transport Security:**
  - **Wi-Fi mode:** Self-signed X.509 certificate generated via `rcgen`, served over `rustls`, with **SHA-256 certificate fingerprint pinning** verified by the Android client (`dio` + `WebSocket`).
  - **USB mode:** Plaintext HTTP/WS restricted to `127.0.0.1` loopback over `adb reverse tcp:53317 tcp:53317` (enforced by Android's `network_security_config.xml`).
- **Transfers:** Chunked upload/download (`256 KiB` default), out-of-order chunk writes, resume via `missing_chunks` on `POST /api/v1/transfers/init`, cancel cleanup, HTTP `Range` support on `GET /api/v1/transfers/{id}/file`, filename traversal sanitization, and full **SHA-256** verification.

---

## Desktop Setup & Run Commands

### Run Tests
```bash
cd desktop
cargo test --workspace
```

### Start Server in Wi-Fi Mode (TLS + mDNS + QR in Terminal)
```bash
cd desktop
cargo run -p lanlink-cli -- serve --mode wifi --port 53317
```

### Start Server in USB Mode (Plaintext Loopback + Auto `adb reverse`)
```bash
cd desktop
cargo run -p lanlink-cli -- serve --mode usb --port 53317
```

### Stage a Desktop File for Phone Download
```bash
cd desktop
cargo run -p lanlink-cli -- serve --mode usb --share /path/to/file.zip
```

### Launch Desktop GUI (`egui` / `eframe` + optional System Tray)
```bash
cd desktop
cargo run -p lanlink-ui --features gui,tray
```
*(Add `-- --usb` to launch directly in USB loopback mode. On Linux, `desktop-clipboard` uses `arboard` over X11/Wayland; `tray` requires system tray headers such as `libayatana-appindicator3-dev`.)*

---

## USB Cable Setup (Zero Router / Firewall)

1. Enable **Developer Options** and **USB Debugging** on your Android phone.
2. Connect the phone via USB and authorize the RSA prompt.
3. Run the helper script (or pass `--adb-reverse` to `lanlink serve`):
   - **Linux / macOS:** `./scripts/usb-connect.sh 53317 reverse`
   - **Windows (PowerShell):** `.\scripts\usb-connect.ps1 -Port 53317 -Mode reverse`
4. Open the Android app → **Pair** tab → tap **Probe** (auto-detects `http://127.0.0.1:53317`) → enter the 6-digit PIN shown on desktop (or paste the QR URI).

---

## Firewall Notes (Wi-Fi Mode)

Allow inbound TCP port `53317` (and UDP `5353` for mDNS discovery `_lanlink._tcp.local.`):

- **Linux (UFW):**
  ```bash
  sudo ufw allow 53317/tcp
  sudo ufw allow 5353/udp
  ```
- **Windows (PowerShell as Admin):**
  ```powershell
  New-NetFirewallRule -DisplayName "LANLink Server" -Direction Inbound -Protocol TCP -LocalPort 53317 -Action Allow
  ```
- **macOS:** Accept the incoming connection prompt for `lanlink` on first launch (or allow in System Settings → Network → Firewall).

---

## Mobile App (Flutter Android)

```bash
cd mobile
flutter pub get
flutter analyze
flutter test
flutter build apk --release
```

---

## Install on Windows PC & Android

### Windows PC

#### Option A: Direct Command-Line Install from Source (Recommended if no release is published yet)

Prerequisites: [Git](https://git-scm.com/download/win), [Rust](https://rustup.rs/), and (for USB mode) Android Platform Tools (`adb`).

Run in **PowerShell** (as Administrator if you want firewall rules added automatically):

```powershell
# 1. (Optional) Install ADB for USB cable mode
winget install Google.PlatformTools

# 2. Clone the repo and run the installer (builds & installs lanlink.exe + lanlink-desktop.exe)
git clone https://github.com/YasineBoujnah/phonetopc.git
cd phonetopc
.\scripts\install-windows.ps1 -AddFirewallRule -CreateShortcuts
```

This installs `lanlink.exe`, `lanlink-desktop.exe`, and `usb-connect.ps1` to `%LOCALAPPDATA%\LANLink\bin`, adds it to your user `PATH`, adds Windows Firewall rules for TCP `53317` and UDP `5353`, and creates Desktop shortcuts for both **Wi-Fi** and **USB** modes.

#### Option B: Install Prebuilt Bundle (`lanlink-windows-x64.zip`)

The [`.github/workflows/build.yml`](./.github/workflows/build.yml) workflow builds and uploads `lanlink-windows-x64.zip` as a GitHub Actions artifact on every push to `main` (and attaches it to GitHub Releases on `v*` tags).

1. Download **`lanlink-windows-x64.zip`** from the repository's **Actions** tab (latest run) or **Releases** page.
2. Extract the zip and open **PowerShell** inside the extracted folder.
3. Run:
   ```powershell
   .\install-windows.ps1 -AddFirewallRule -CreateShortcuts
   ```

#### Run on Windows

```powershell
# GUI (Wi-Fi TLS + mDNS mode)
lanlink-desktop

# GUI (USB ADB loopback mode)
lanlink-desktop --usb

# CLI server (Wi-Fi mode)
lanlink serve --mode wifi --port 53317

# CLI server (USB mode + auto adb reverse)
lanlink serve --mode usb --port 53317
```

---

### Android Phone

#### Option A: Direct Command-Line Build & Install Over USB (from Source)

Prerequisites: [Flutter SDK](https://docs.flutter.dev/get-started/install), Android SDK / `adb`, and your phone connected via USB with **Developer Options → USB Debugging** enabled.

```powershell
git clone https://github.com/YasineBoujnah/phonetopc.git
cd phonetopc\mobile
flutter pub get
flutter build apk --release
adb install -r build\app\outputs\flutter-apk\app-release.apk
```

*(If your phone is already recognized by `flutter devices`, you can also run `flutter install --release` directly.)*

#### Option B: Install Prebuilt APK (`lanlink-android.apk`)

1. Download **`lanlink-android.apk`** from the repository's **Actions** tab (latest run) or **Releases** page.
2. Install it using either method:
   - **Direct CLI over USB:**
     ```powershell
     adb install -r lanlink-android.apk
     ```
   - **Manual on phone:** Copy `lanlink-android.apk` to your phone, tap it, allow **Install unknown apps** if prompted, and tap **Install**.

---

### First Connection (Windows ↔ Android)

- **USB mode (fastest, no firewall/router needed):**
  1. Connect your Android phone to your Windows PC via USB and authorize USB Debugging.
  2. Run `lanlink serve --mode usb --port 53317` (or `.\scripts\usb-connect.ps1 -Port 53317 -Mode reverse` + `lanlink-desktop --usb`).
  3. On Android, open **LANLink → Pair** → tap **Probe** → enter the 6-digit PIN shown on your PC (or paste the `lanlink://pair?...` URI).
- **Wi-Fi mode:**
  1. Ensure both devices are on the same Wi-Fi network and firewall rules allow TCP `53317` / UDP `5353`.
  2. Start `lanlink-desktop` or `lanlink serve --mode wifi --port 53317`.
  3. On Android, open **LANLink → Pair**, turn off **USB Loopback Mode**, enter the PC IP, port `53317`, 6-digit PIN, and TLS SHA-256 fingerprint (or paste the full `lanlink://pair?...` URI).


