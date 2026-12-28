import 'dart:async';
import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';
import 'package:permission_handler/permission_handler.dart';

import '../models/device.dart';
import '../models/message_item.dart';
import '../models/protocol.dart';
import '../models/transfer_task.dart';
import '../services/clipboard_service.dart';
import '../services/file_opener_service.dart';
import '../services/storage_service.dart';
import '../services/transfer_service.dart';
import '../services/transport_service.dart';

class AppController extends ChangeNotifier {
  AppController({
    required this.storage,
    required this.transport,
    FileOpenerService? fileOpener,
  })  : transfers = TransferService(transport),
        clipboard = ClipboardService(transport),
        fileOpener = fileOpener ?? FileOpenerService();

  final StorageService storage;
  final TransportService transport;
  final TransferService transfers;
  final ClipboardService clipboard;
  final FileOpenerService fileOpener;

  PairedDesktop? pairedDesktop;
  ServerInfo? usbDetectedServer;
  bool connected = false;
  bool busy = false;
  String? errorMessage;
  String? statusMessage;

  List<MessageItem> messages = [];
  List<TransferRecord> transferItems = [];
  final Map<String, String> localDownloadedPaths = {};
  ClipboardSnapshot? latestClipboard;

  StreamSubscription<TransportEvent>? _eventSub;

  String get deviceId => storage.getOrCreateDeviceId();
  String get deviceName => storage.getDeviceName();

  Future<void> initialize() async {
    messages = await storage.loadMessages();
    pairedDesktop = storage.loadPairedDesktop();
    _eventSub = transport.events.listen(_handleWsEvent);
    notifyListeners();

    await detectUsbLoopback();
    if (pairedDesktop != null) {
      await syncAll();
    }
  }

  Future<void> detectUsbLoopback({int port = defaultPort}) async {
    usbDetectedServer = await transport.probeUsbLoopback(port: port);
    notifyListeners();
  }

  Future<void> pairWithQrUri(String rawUri) async {
    await _runBusy(() async {
      final parsed = PairingQrPayload.parseUri(rawUri);
      await pairManual(
        host: parsed.host,
        port: parsed.port,
        pin: parsed.pin,
        useTls: parsed.mode != TransportMode.usb,
        mode: parsed.mode,
        pairingSecret: parsed.secret,
        pinnedFingerprint: parsed.certFingerprintSha256,
      );
    });
  }

  Future<void> pairManual({
    required String host,
    required int port,
    required String pin,
    required bool useTls,
    required TransportMode mode,
    String? pairingSecret,
    String? pinnedFingerprint,
  }) async {
    await _runBusy(() async {
      final desktop = await transport.pair(
        host: host.trim(),
        port: port,
        pin: pin.trim(),
        deviceId: deviceId,
        deviceName: deviceName,
        useTls: useTls,
        mode: mode,
        pairingSecret: pairingSecret,
        pinnedFingerprintSha256: pinnedFingerprint,
      );
      pairedDesktop = desktop;
      await storage.savePairedDesktop(desktop);
      statusMessage = 'Paired with ${desktop.serverDeviceName}';
      await syncAll();
    });
  }

  Future<void> unpair() async {
    await transport.disconnectWebSocket();
    await storage.clearPairedDesktop();
    pairedDesktop = null;
    connected = false;
    statusMessage = 'Disconnected';
    notifyListeners();
  }

  Future<void> syncAll() async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    try {
      await transport.connectWebSocket(desktop);
      connected = true;
      final remoteMsgs = await transport.fetchMessages(desktop);
      messages = remoteMsgs;
      for (final m in remoteMsgs) {
        await storage.saveMessage(m);
      }
      transferItems = await transport.fetchTransfers(desktop);
      latestClipboard = await transport.fetchClipboard(desktop);
      errorMessage = null;
    } catch (e) {
      connected = false;
      errorMessage = e.toString();
    }
    notifyListeners();
  }

  Future<void> sendMessage(String body, {MessageKind kind = MessageKind.message}) async {
    final desktop = pairedDesktop;
    if (desktop == null || body.trim().isEmpty) return;
    await _runBusy(() async {
      final msg = await transport.sendMessage(
        desktop,
        body: body.trim(),
        kind: kind,
        senderName: deviceName,
      );
      _upsertMessage(msg);
      await storage.saveMessage(msg);
      statusMessage = 'Message sent';
    });
  }

  Future<void> pushClipboardFromDevice() async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      latestClipboard = await clipboard.pushLocalClipboard(
        desktop,
        deviceName: deviceName,
      );
      statusMessage = 'Clipboard sent to desktop';
    });
  }

  Future<void> pushClipboardText(String text) async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      latestClipboard = await clipboard.pushText(
        desktop,
        text,
        deviceName: deviceName,
      );
      statusMessage = 'Clipboard updated on desktop';
    });
  }

  Future<void> pullClipboardToDevice() async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      latestClipboard = await clipboard.pullToLocalClipboard(desktop);
      statusMessage = 'Desktop clipboard copied';
    });
  }

  Future<void> pickAndUploadFiles() async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _requestStoragePermission();
    final files = await FilePicker.pickFiles();
    if (files.isEmpty) return;

    await _runBusy(() async {
      for (final picked in files) {
        final path = picked.path;
        if (path == null) continue;
        final file = File(path);
        await transfers.uploadFile(
          desktop,
          file: file,
          fileName: picked.name,
          onProgress: _upsertTransfer,
        );
      }
      statusMessage = 'Upload complete (SHA-256 verified)';
    });
  }

  Future<void> resumeUpload(TransferRecord record, String localFilePath) async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      await transfers.uploadFile(
        desktop,
        file: File(localFilePath),
        fileName: record.fileName,
        resumeTransferId: record.id,
        chunkSize: record.chunkSize,
        onProgress: _upsertTransfer,
      );
      statusMessage = 'Resumed ${record.fileName}';
    });
  }

  String? localPathFor(String transferId) => localDownloadedPaths[transferId];

  Future<void> downloadTransfer(TransferRecord record) async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      final tempDir = await getTemporaryDirectory();
      final stagingDir = Directory('${tempDir.path}/lanlink_downloads');
      final downloaded = await transfers.downloadFile(
        desktop,
        record: record,
        destinationDir: stagingDir,
        onProgress: _upsertTransfer,
      );
      final publicRef = await fileOpener.saveToPublicDownloads(
        sourcePath: downloaded.path,
        fileName: record.fileName,
        mimeType: record.mimeType,
      );
      if (publicRef != downloaded.path && await downloaded.exists()) {
        await downloaded.delete();
      }
      localDownloadedPaths[record.id] = publicRef;
      statusMessage = 'Saved to Downloads/LANLink/${record.fileName}';
    });
  }

  Future<void> openDownloadedTransfer(TransferRecord record) async {
    final saved = localDownloadedPaths[record.id];
    if (saved == null) return;
    await _runBusy(() async {
      await fileOpener.openFile(
        pathOrUri: saved,
        mimeType: record.mimeType,
      );
    });
  }

  Future<void> cancelTransfer(String transferId) async {
    final desktop = pairedDesktop;
    if (desktop == null) return;
    await _runBusy(() async {
      await transfers.cancel(desktop, transferId);
      transferItems = await transport.fetchTransfers(desktop);
      statusMessage = 'Transfer cancelled';
    });
  }

  Future<void> _requestStoragePermission() async {
    try {
      await Permission.photos.request();
      await Permission.videos.request();
    } catch (_) {
      // Android 13+ system photo/file picker often grants URI access directly.
    }
  }

  void _handleWsEvent(TransportEvent event) {
    switch (event.type) {
      case 'message_created':
        final raw = event.raw['message'] as Map<String, dynamic>?;
        if (raw != null) {
          final item = MessageItem.fromJson(raw);
          _upsertMessage(item);
          storage.saveMessage(item);
          notifyListeners();
        }
        break;
      case 'clipboard_updated':
        final raw = event.raw['clipboard'] as Map<String, dynamic>?;
        if (raw != null) {
          latestClipboard = ClipboardSnapshot.fromJson(raw);
          notifyListeners();
        }
        break;
      case 'transfer_updated':
        final raw = event.raw['transfer'] as Map<String, dynamic>?;
        if (raw != null) {
          _upsertTransfer(TransferRecord.fromJson(raw));
        }
        break;
    }
  }

  void _upsertMessage(MessageItem item) {
    final idx = messages.indexWhere((m) => m.id == item.id);
    if (idx >= 0) {
      messages[idx] = item;
    } else {
      messages.add(item);
    }
    notifyListeners();
  }

  void _upsertTransfer(TransferRecord rec) {
    final idx = transferItems.indexWhere((t) => t.id == rec.id);
    if (idx >= 0) {
      transferItems[idx] = rec;
    } else {
      transferItems.insert(0, rec);
    }
    notifyListeners();
  }

  Future<void> _runBusy(Future<void> Function() action) async {
    busy = true;
    errorMessage = null;
    notifyListeners();
    try {
      await action();
    } catch (e) {
      errorMessage = e.toString();
    } finally {
      busy = false;
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _eventSub?.cancel();
    transport.dispose();
    super.dispose();
  }
}
