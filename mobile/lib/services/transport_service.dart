import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:dio/dio.dart';
import 'package:dio/io.dart';
import 'package:web_socket_channel/io.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

import '../models/device.dart';
import '../models/message_item.dart';
import '../models/protocol.dart';
import '../models/transfer_task.dart';

class TransportEvent {
  const TransportEvent({required this.type, required this.raw});

  final String type;
  final Map<String, dynamic> raw;
}

class TransportService {
  TransportService({Dio? dio}) : _injectedDio = dio;

  final Dio? _injectedDio;
  WebSocketChannel? _wsChannel;
  StreamSubscription<dynamic>? _wsSub;
  final _eventsController = StreamController<TransportEvent>.broadcast();

  Stream<TransportEvent> get events => _eventsController.stream;

  /// Builds a Dio client that verifies self-signed Wi-Fi TLS certificates by
  /// matching their DER SHA-256 fingerprint, while allowing plaintext loopback
  /// for USB ADB reverse/forward mode.
  Dio buildClient({
    required String baseUrl,
    String? token,
    String? pinnedFingerprintSha256,
  }) {
    final dio = _injectedDio ?? Dio();
    dio.options = BaseOptions(
      baseUrl: baseUrl,
      connectTimeout: const Duration(seconds: 6),
      receiveTimeout: const Duration(seconds: 30),
      headers: {
        if (token != null && token.isNotEmpty) 'Authorization': 'Bearer $token',
      },
    );

    if (_injectedDio == null) {
      dio.httpClientAdapter = IOHttpClientAdapter(
        createHttpClient: () {
          final client = HttpClient();
          client.badCertificateCallback =
              (X509Certificate cert, String host, int port) {
            if (pinnedFingerprintSha256 == null ||
                pinnedFingerprintSha256.isEmpty) {
              return false;
            }
            final actualFp = sha256.convert(cert.der).toString().toLowerCase();
            return actualFp == pinnedFingerprintSha256.trim().toLowerCase();
          };
          return client;
        },
      );
    }
    return dio;
  }

  /// Auto-detect USB ADB reverse tunnel at `http://127.0.0.1:<port>`.
  Future<ServerInfo?> probeUsbLoopback({int port = defaultPort}) async {
    try {
      return await fetchServerInfo(
        host: usbLoopbackHost,
        port: port,
        useTls: false,
      );
    } catch (_) {
      return null;
    }
  }

  Future<ServerInfo> fetchServerInfo({
    required String host,
    required int port,
    required bool useTls,
    String? pinnedFingerprintSha256,
  }) async {
    final scheme = useTls ? 'https' : 'http';
    final dio = buildClient(
      baseUrl: '$scheme://$host:$port',
      pinnedFingerprintSha256: pinnedFingerprintSha256,
    );
    final res = await dio.get<Map<String, dynamic>>('/api/v1/info');
    return ServerInfo.fromJson(res.data ?? const {});
  }

  Future<PairedDesktop> pair({
    required String host,
    required int port,
    required String pin,
    required String deviceId,
    required String deviceName,
    required bool useTls,
    required TransportMode mode,
    String? pairingSecret,
    String? pinnedFingerprintSha256,
  }) async {
    final scheme = useTls ? 'https' : 'http';
    final dio = buildClient(
      baseUrl: '$scheme://$host:$port',
      pinnedFingerprintSha256: pinnedFingerprintSha256,
    );
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/pair',
      data: {
        'protocol_version': protocolVersion,
        'pin': pin.trim(),
        'pairing_secret': pairingSecret,
        'device_id': deviceId,
        'device_name': deviceName,
        'platform': 'android',
      },
    );
    final body = res.data ?? const {};
    return PairedDesktop(
      serverDeviceId: body['server_device_id'] as String,
      serverDeviceName: body['server_device_name'] as String,
      host: host,
      port: port,
      token: body['token'] as String,
      useTls: useTls,
      mode: mode,
      certFingerprintSha256:
          body['cert_fingerprint_sha256'] as String? ?? pinnedFingerprintSha256,
    );
  }

  Future<void> connectWebSocket(PairedDesktop desktop) async {
    await disconnectWebSocket();
    final uri = Uri.parse(desktop.wsUrl);
    if (desktop.useTls && desktop.certFingerprintSha256 != null) {
      final httpClient = HttpClient();
      final pinned = desktop.certFingerprintSha256!.toLowerCase();
      httpClient.badCertificateCallback =
          (X509Certificate cert, String host, int port) {
        return sha256.convert(cert.der).toString().toLowerCase() == pinned;
      };
      final ws = await WebSocket.connect(
        uri.toString(),
        customClient: httpClient,
      );
      _wsChannel = IOWebSocketChannel(ws);
    } else {
      _wsChannel = WebSocketChannel.connect(uri);
    }

    _wsSub = _wsChannel!.stream.listen(
      (dynamic data) {
        if (data is String) {
          try {
            final env = jsonDecode(data) as Map<String, dynamic>;
            final payload = env['payload'] as Map<String, dynamic>?;
            if (payload != null && payload['type'] is String) {
              _eventsController.add(
                TransportEvent(type: payload['type'] as String, raw: payload),
              );
            }
          } catch (_) {}
        }
      },
      onError: (_) {},
      onDone: () {},
    );
  }

  Future<void> disconnectWebSocket() async {
    await _wsSub?.cancel();
    _wsSub = null;
    await _wsChannel?.sink.close();
    _wsChannel = null;
  }

  Future<List<MessageItem>> fetchMessages(PairedDesktop desktop) async {
    final dio = _clientFor(desktop);
    final res = await dio.get<List<dynamic>>('/api/v1/messages');
    return (res.data ?? const [])
        .map((e) => MessageItem.fromJson(e as Map<String, dynamic>))
        .toList();
  }

  Future<MessageItem> sendMessage(
    PairedDesktop desktop, {
    required String body,
    MessageKind kind = MessageKind.message,
    String? senderName,
  }) async {
    final dio = _clientFor(desktop);
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/messages',
      data: {
        'body': body,
        'kind': kind.toWire(),
        'sender_name': senderName,
      },
    );
    return MessageItem.fromJson(res.data ?? const {});
  }

  Future<ClipboardSnapshot> fetchClipboard(PairedDesktop desktop) async {
    final dio = _clientFor(desktop);
    final res = await dio.get<Map<String, dynamic>>('/api/v1/clipboard');
    return ClipboardSnapshot.fromJson(res.data ?? const {});
  }

  Future<ClipboardSnapshot> pushClipboard(
    PairedDesktop desktop,
    String text, {
    String? sourceName,
  }) async {
    final dio = _clientFor(desktop);
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/clipboard',
      data: {
        'text': text,
        'source_name': sourceName,
      },
    );
    return ClipboardSnapshot.fromJson(res.data ?? const {});
  }

  Future<List<TransferRecord>> fetchTransfers(PairedDesktop desktop) async {
    final dio = _clientFor(desktop);
    final res = await dio.get<List<dynamic>>('/api/v1/transfers');
    return (res.data ?? const [])
        .map((e) => TransferRecord.fromJson(e as Map<String, dynamic>))
        .toList();
  }

  Future<TransferInitResponse> initTransfer(
    PairedDesktop desktop, {
    String? transferId,
    required String fileName,
    required int fileSize,
    required String sha256Hex,
    required TransferDirection direction,
    int chunkSize = defaultChunkSize,
    String? mimeType,
  }) async {
    final dio = _clientFor(desktop);
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/transfers/init',
      data: {
        'protocol_version': protocolVersion,
        'transfer_id': transferId,
        'file_name': fileName,
        'mime_type': mimeType,
        'file_size': fileSize,
        'chunk_size': chunkSize,
        'sha256': sha256Hex,
        'direction': direction.toWire(),
      },
    );
    return TransferInitResponse.fromJson(res.data ?? const {});
  }

  Future<ChunkUploadAck> uploadChunk(
    PairedDesktop desktop, {
    required String transferId,
    required int chunkIndex,
    required Uint8List bytes,
    required String chunkSha256Hex,
    CancelToken? cancelToken,
  }) async {
    final dio = _clientFor(desktop);
    final res = await dio.put<Map<String, dynamic>>(
      '/api/v1/transfers/$transferId/chunks/$chunkIndex',
      data: Stream.fromIterable([bytes]),
      cancelToken: cancelToken,
      options: Options(
        headers: {
          'Content-Type': 'application/octet-stream',
          'Content-Length': bytes.length,
          'X-Chunk-Sha256': chunkSha256Hex,
        },
      ),
    );
    return ChunkUploadAck.fromJson(res.data ?? const {});
  }

  Future<Uint8List> downloadChunk(
    PairedDesktop desktop, {
    required String transferId,
    required int chunkIndex,
    CancelToken? cancelToken,
  }) async {
    final dio = _clientFor(desktop);
    final res = await dio.get<List<int>>(
      '/api/v1/transfers/$transferId/chunks/$chunkIndex',
      cancelToken: cancelToken,
      options: Options(responseType: ResponseType.bytes),
    );
    return Uint8List.fromList(res.data ?? const []);
  }

  Future<TransferRecord> completeTransfer(
    PairedDesktop desktop,
    String transferId,
  ) async {
    final dio = _clientFor(desktop);
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/transfers/$transferId/complete',
    );
    return TransferRecord.fromJson(res.data ?? const {});
  }

  Future<TransferRecord> cancelTransfer(
    PairedDesktop desktop,
    String transferId,
  ) async {
    final dio = _clientFor(desktop);
    final res = await dio.post<Map<String, dynamic>>(
      '/api/v1/transfers/$transferId/cancel',
    );
    return TransferRecord.fromJson(res.data ?? const {});
  }

  Dio _clientFor(PairedDesktop desktop) => buildClient(
        baseUrl: desktop.baseUrl,
        token: desktop.token,
        pinnedFingerprintSha256:
            desktop.useTls ? desktop.certFingerprintSha256 : null,
      );

  Future<void> dispose() async {
    await disconnectWebSocket();
    await _eventsController.close();
  }
}
