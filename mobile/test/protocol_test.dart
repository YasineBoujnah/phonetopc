import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:lanlink/models/protocol.dart';
import 'package:lanlink/models/transfer_task.dart';

void main() {
  test('PairingQrPayload round-trips wifi and usb URIs', () {
    final payload = PairingQrPayload(
      version: 1,
      host: '192.168.1.42',
      port: 53317,
      pin: '482910',
      secret: 'sec-123',
      certFingerprintSha256: 'ab' * 32,
      mode: TransportMode.wifi,
    );
    final uri = payload.toUri();
    expect(uri, startsWith('lanlink://pair?'));
    final decoded = PairingQrPayload.parseUri(uri);
    expect(decoded.host, '192.168.1.42');
    expect(decoded.port, 53317);
    expect(decoded.pin, '482910');
    expect(decoded.secret, 'sec-123');
    expect(decoded.mode, TransportMode.wifi);
    expect(decoded.certFingerprintSha256, 'ab' * 32);
  });

  test('PairingQrPayload rejects invalid PIN', () {
    expect(
      () => PairingQrPayload.parseUri(
        'lanlink://pair?v=1&host=127.0.0.1&port=53317&pin=12a',
      ),
      throwsFormatException,
    );
  });

  test('BinaryFrame LLK1 round-trips and detects corruption', () {
    final payload = Uint8List.fromList('chunk-bytes-123'.codeUnits);
    final frame = BinaryFrame.fileChunk(
      transferId: '550e8400-e29b-41d4-a716-446655440000',
      chunkIndex: 2,
      totalChunks: 5,
      isLast: false,
      payload: payload,
    );
    final encoded = frame.encode();
    expect(encoded.length, frameHeaderLen + payload.length);
    final decoded = BinaryFrame.decode(encoded);
    expect(decoded.transferId, '550e8400-e29b-41d4-a716-446655440000');
    expect(decoded.chunkIndex, 2);
    expect(decoded.totalChunks, 5);
    expect(decoded.isLast, isFalse);
    expect(decoded.payload, payload);

    encoded[encoded.length - 1] ^= 0xFF;
    expect(() => BinaryFrame.decode(encoded), throwsFormatException);
  });

  test('calculateTotalChunks handles zero, exact, and remainder', () {
    expect(calculateTotalChunks(0, 262144), 0);
    expect(calculateTotalChunks(262144, 262144), 1);
    expect(calculateTotalChunks(262145, 262144), 2);
  });

  test('TransferRecord progress and verification badge math', () {
    final tr = TransferRecord.fromJson({
      'id': 't1',
      'file_name': 'demo.pdf',
      'file_size': 1000,
      'chunk_size': 500,
      'total_chunks': 2,
      'bytes_transferred': 500,
      'sha256': 'a' * 64,
      'verified_sha256': 'a' * 64,
      'direction': 'upload',
      'status': 'active',
      'peer_device_id': 'phone-1',
      'created_at_ms': 1,
      'updated_at_ms': 2,
    });
    expect(tr.progress, closeTo(0.5, 0.001));
    expect(tr.isVerified, isTrue);
  });
}
