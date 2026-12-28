import 'dart:typed_data';

import 'package:uuid/uuid.dart';

const int protocolVersion = 1;
const int defaultPort = 53317;
const String usbLoopbackHost = '127.0.0.1';
const int defaultChunkSize = 256 * 1024;
const String frameMagic = 'LLK1';
const int frameHeaderLen = 48;
const int flagLastChunk = 0x0001;

enum TransportMode {
  wifi,
  usb,
  unknown;

  String toWire() => name;

  static TransportMode fromWire(String? value) {
    switch (value) {
      case 'wifi':
        return TransportMode.wifi;
      case 'usb':
        return TransportMode.usb;
      default:
        return TransportMode.unknown;
    }
  }
}

enum MessageKind {
  message,
  note,
  link;

  String toWire() => name;

  static MessageKind fromWire(String? value) {
    switch (value) {
      case 'note':
        return MessageKind.note;
      case 'link':
        return MessageKind.link;
      default:
        return MessageKind.message;
    }
  }
}

enum TransferDirection {
  upload,
  download;

  String toWire() => name;

  static TransferDirection fromWire(String? value) {
    return value == 'download'
        ? TransferDirection.download
        : TransferDirection.upload;
  }
}

enum TransferStatus {
  pending,
  active,
  paused,
  verifying,
  completed,
  failed,
  cancelled;

  String toWire() => name;

  static TransferStatus fromWire(String? value) {
    return TransferStatus.values.firstWhere(
      (e) => e.name == value,
      orElse: () => TransferStatus.pending,
    );
  }
}

class PairingQrPayload {
  const PairingQrPayload({
    required this.version,
    required this.host,
    required this.port,
    required this.pin,
    this.secret,
    this.certFingerprintSha256,
    this.mode = TransportMode.wifi,
  });

  final int version;
  final String host;
  final int port;
  final String pin;
  final String? secret;
  final String? certFingerprintSha256;
  final TransportMode mode;

  String toUri() {
    final params = <String, String>{
      'v': '$version',
      'host': host,
      'port': '$port',
      'pin': pin,
      'mode': mode == TransportMode.usb ? 'usb' : 'wifi',
    };
    if (secret != null && secret!.isNotEmpty) {
      params['secret'] = secret!;
    }
    if (certFingerprintSha256 != null && certFingerprintSha256!.isNotEmpty) {
      params['fp'] = certFingerprintSha256!;
    }
    return Uri(
      scheme: 'lanlink',
      host: 'pair',
      queryParameters: params,
    ).toString();
  }

  static PairingQrPayload parseUri(String raw) {
    final uri = Uri.parse(raw.trim());
    if (uri.scheme != 'lanlink') {
      throw const FormatException('Unsupported URI scheme: expected lanlink');
    }
    final q = uri.queryParameters;
    final host = q['host'];
    final portRaw = q['port'];
    final pin = q['pin'];
    if (host == null || host.isEmpty) {
      throw const FormatException('Missing host in pairing URI');
    }
    final port = int.tryParse(portRaw ?? '');
    if (port == null || port <= 0 || port > 65535) {
      throw const FormatException('Invalid port in pairing URI');
    }
    if (pin == null || !RegExp(r'^\d{6}$').hasMatch(pin)) {
      throw const FormatException('Invalid PIN: expected 6 digits');
    }
    return PairingQrPayload(
      version: int.tryParse(q['v'] ?? '') ?? protocolVersion,
      host: host,
      port: port,
      pin: pin,
      secret: q['secret'],
      certFingerprintSha256: q['fp'],
      mode: TransportMode.fromWire(q['mode'] ?? 'wifi'),
    );
  }
}

/// Fixed 48-byte big-endian binary frame (`LLK1`) matching desktop Rust crate.
class BinaryFrame {
  const BinaryFrame({
    required this.frameType,
    required this.flags,
    required this.transferId,
    required this.chunkIndex,
    required this.totalChunks,
    required this.payload,
  });

  final int frameType; // 1 = file_chunk, 2 = file_chunk_ack
  final int flags;
  final String transferId;
  final int chunkIndex;
  final int totalChunks;
  final Uint8List payload;

  bool get isLast => (flags & flagLastChunk) != 0;

  factory BinaryFrame.fileChunk({
    required String transferId,
    required int chunkIndex,
    required int totalChunks,
    required bool isLast,
    required Uint8List payload,
  }) {
    return BinaryFrame(
      frameType: 1,
      flags: isLast ? flagLastChunk : 0,
      transferId: transferId,
      chunkIndex: chunkIndex,
      totalChunks: totalChunks,
      payload: payload,
    );
  }

  Uint8List encode() {
    final total = frameHeaderLen + payload.length;
    final out = Uint8List(total);
    final bd = ByteData.sublistView(out);
    for (var i = 0; i < 4; i++) {
      out[i] = frameMagic.codeUnitAt(i);
    }
    out[4] = protocolVersion;
    out[5] = frameType;
    bd.setUint16(6, flags, Endian.big);
    final idBytes = Uuid.parse(transferId);
    out.setRange(8, 24, idBytes);
    bd.setUint32(24, chunkIndex, Endian.big);
    bd.setUint32(28, totalChunks, Endian.big);
    bd.setUint32(32, payload.length, Endian.big);
    bd.setUint32(36, crc32(payload), Endian.big);
    out.setRange(frameHeaderLen, total, payload);
    return out;
  }

  static BinaryFrame decode(Uint8List bytes) {
    if (bytes.length < frameHeaderLen) {
      throw FormatException('Frame too short: ${bytes.length} bytes');
    }
    final magic = String.fromCharCodes(bytes.sublist(0, 4));
    if (magic != frameMagic) {
      throw FormatException('Invalid frame magic: $magic');
    }
    final version = bytes[4];
    if (version != protocolVersion) {
      throw FormatException('Unsupported protocol version: $version');
    }
    final bd = ByteData.sublistView(bytes);
    final frameType = bytes[5];
    final flags = bd.getUint16(6, Endian.big);
    final transferId = Uuid.unparse(bytes.sublist(8, 24));
    final chunkIndex = bd.getUint32(24, Endian.big);
    final totalChunks = bd.getUint32(28, Endian.big);
    final payloadLen = bd.getUint32(32, Endian.big);
    final expectedCrc = bd.getUint32(36, Endian.big);
    if (bytes.length < frameHeaderLen + payloadLen) {
      throw const FormatException('Truncated binary frame payload');
    }
    final payload = Uint8List.sublistView(
      bytes,
      frameHeaderLen,
      frameHeaderLen + payloadLen,
    );
    final actualCrc = crc32(payload);
    if (actualCrc != expectedCrc) {
      throw FormatException(
        'CRC32 mismatch: expected $expectedCrc, got $actualCrc',
      );
    }
    return BinaryFrame(
      frameType: frameType,
      flags: flags,
      transferId: transferId,
      chunkIndex: chunkIndex,
      totalChunks: totalChunks,
      payload: Uint8List.fromList(payload),
    );
  }
}

int crc32(List<int> data) {
  var crc = 0xFFFFFFFF;
  for (final byte in data) {
    crc ^= byte;
    for (var i = 0; i < 8; i++) {
      if ((crc & 1) != 0) {
        crc = (crc >> 1) ^ 0xEDB88320;
      } else {
        crc = crc >> 1;
      }
    }
  }
  return (~crc) & 0xFFFFFFFF;
}

int calculateTotalChunks(int fileSize, int chunkSize) {
  if (fileSize <= 0) return 0;
  final cs = chunkSize <= 0 ? defaultChunkSize : chunkSize;
  return (fileSize + cs - 1) ~/ cs;
}
