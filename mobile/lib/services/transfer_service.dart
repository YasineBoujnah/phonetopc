import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:dio/dio.dart';

import '../models/device.dart';
import '../models/protocol.dart';
import '../models/transfer_task.dart';
import 'transport_service.dart';

typedef ProgressCallback = void Function(TransferRecord updated);

class TransferService {
  TransferService(this._transport);

  final TransportService _transport;
  final Map<String, CancelToken> _activeTokens = {};

  /// Upload a local file in verified chunks with automatic resume support.
  Future<TransferRecord> uploadFile(
    PairedDesktop desktop, {
    required File file,
    required String fileName,
    String? resumeTransferId,
    int chunkSize = defaultChunkSize,
    ProgressCallback? onProgress,
  }) async {
    final totalSize = await file.length();
    final fullDigest = await sha256.bind(file.openRead()).first;
    final fullSha = fullDigest.toString();

    final init = await _transport.initTransfer(
      desktop,
      transferId: resumeTransferId,
      fileName: fileName,
      fileSize: totalSize,
      sha256Hex: fullSha,
      direction: TransferDirection.upload,
      chunkSize: chunkSize,
    );

    var current = init.transfer;
    final cancelToken = CancelToken();
    _activeTokens[current.id] = cancelToken;
    onProgress?.call(current);

    final raf = await file.open();
    try {
      for (final chunkIdx in init.missingChunks) {
        if (cancelToken.isCancelled) break;
        final offset = chunkIdx * current.chunkSize;
        final remaining = totalSize - offset;
        final len = remaining < current.chunkSize ? remaining : current.chunkSize;
        await raf.setPosition(offset);
        final chunkBytes = await raf.read(len);
        final chunkSha = sha256.convert(chunkBytes).toString();

        final ack = await _transport.uploadChunk(
          desktop,
          transferId: current.id,
          chunkIndex: chunkIdx,
          bytes: chunkBytes,
          chunkSha256Hex: chunkSha,
          cancelToken: cancelToken,
        );
        current = current.copyWith(
          bytesTransferred: ack.bytesTransferred,
          status: TransferStatus.active,
        );
        onProgress?.call(current);
      }

      if (cancelToken.isCancelled) {
        return current.copyWith(status: TransferStatus.cancelled);
      }

      final completed = await _transport.completeTransfer(desktop, current.id);
      onProgress?.call(completed);
      return completed;
    } finally {
      await raf.close();
      _activeTokens.remove(current.id);
    }
  }

  /// Download a desktop-staged file chunk-by-chunk with SHA-256 verification.
  Future<File> downloadFile(
    PairedDesktop desktop, {
    required TransferRecord record,
    required Directory destinationDir,
    ProgressCallback? onProgress,
  }) async {
    await destinationDir.create(recursive: true);
    final safeName = record.fileName.replaceAll(RegExp(r'[/\\]'), '_');
    final partFile = File('${destinationDir.path}/.${record.id}.part');
    final targetFile = File('${destinationDir.path}/$safeName');

    final cancelToken = CancelToken();
    _activeTokens[record.id] = cancelToken;

    final sink = partFile.openWrite(mode: FileMode.write);
    var transferred = 0;
    try {
      for (var i = 0; i < record.totalChunks; i++) {
        if (cancelToken.isCancelled) {
          throw StateError('Transfer cancelled');
        }
        final Uint8List chunk = await _transport.downloadChunk(
          desktop,
          transferId: record.id,
          chunkIndex: i,
          cancelToken: cancelToken,
        );
        sink.add(chunk);
        transferred += chunk.length;
        onProgress?.call(
          record.copyWith(
            bytesTransferred: transferred,
            status: TransferStatus.active,
          ),
        );
      }
      await sink.flush();
    } finally {
      await sink.close();
      _activeTokens.remove(record.id);
    }

    final digest = await sha256.bind(partFile.openRead()).first;
    if (digest.toString().toLowerCase() != record.sha256.toLowerCase()) {
      await partFile.delete();
      throw FormatException(
        'SHA-256 verification failed for ${record.fileName}',
      );
    }

    if (await targetFile.exists()) {
      await targetFile.delete();
    }
    final saved = await partFile.rename(targetFile.path);
    onProgress?.call(
      record.copyWith(
        bytesTransferred: record.fileSize,
        verifiedSha256: digest.toString(),
        status: TransferStatus.completed,
        savedPath: saved.path,
      ),
    );
    return saved;
  }

  Future<void> cancel(PairedDesktop desktop, String transferId) async {
    _activeTokens[transferId]?.cancel('cancelled by user');
    await _transport.cancelTransfer(desktop, transferId);
  }
}
