import 'protocol.dart';

class TransferRecord {
  const TransferRecord({
    required this.id,
    required this.fileName,
    this.mimeType,
    required this.fileSize,
    required this.chunkSize,
    required this.totalChunks,
    required this.bytesTransferred,
    required this.sha256,
    this.verifiedSha256,
    required this.direction,
    required this.status,
    required this.peerDeviceId,
    this.savedPath,
    this.error,
    required this.createdAtMs,
    required this.updatedAtMs,
  });

  final String id;
  final String fileName;
  final String? mimeType;
  final int fileSize;
  final int chunkSize;
  final int totalChunks;
  final int bytesTransferred;
  final String sha256;
  final String? verifiedSha256;
  final TransferDirection direction;
  final TransferStatus status;
  final String peerDeviceId;
  final String? savedPath;
  final String? error;
  final int createdAtMs;
  final int updatedAtMs;

  double get progress {
    if (fileSize <= 0) return status == TransferStatus.completed ? 1.0 : 0.0;
    return (bytesTransferred / fileSize).clamp(0.0, 1.0);
  }

  bool get isVerified =>
      verifiedSha256 != null &&
      verifiedSha256!.toLowerCase() == sha256.toLowerCase();

  TransferRecord copyWith({
    int? bytesTransferred,
    TransferStatus? status,
    String? verifiedSha256,
    String? savedPath,
    String? error,
    int? updatedAtMs,
  }) {
    return TransferRecord(
      id: id,
      fileName: fileName,
      mimeType: mimeType,
      fileSize: fileSize,
      chunkSize: chunkSize,
      totalChunks: totalChunks,
      bytesTransferred: bytesTransferred ?? this.bytesTransferred,
      sha256: sha256,
      verifiedSha256: verifiedSha256 ?? this.verifiedSha256,
      direction: direction,
      status: status ?? this.status,
      peerDeviceId: peerDeviceId,
      savedPath: savedPath ?? this.savedPath,
      error: error ?? this.error,
      createdAtMs: createdAtMs,
      updatedAtMs: updatedAtMs ?? this.updatedAtMs,
    );
  }

  factory TransferRecord.fromJson(Map<String, dynamic> json) {
    return TransferRecord(
      id: json['id'] as String,
      fileName: json['file_name'] as String? ?? 'file',
      mimeType: json['mime_type'] as String?,
      fileSize: json['file_size'] as int? ?? 0,
      chunkSize: json['chunk_size'] as int? ?? defaultChunkSize,
      totalChunks: json['total_chunks'] as int? ?? 0,
      bytesTransferred: json['bytes_transferred'] as int? ?? 0,
      sha256: json['sha256'] as String? ?? '',
      verifiedSha256: json['verified_sha256'] as String?,
      direction: TransferDirection.fromWire(json['direction'] as String?),
      status: TransferStatus.fromWire(json['status'] as String?),
      peerDeviceId: json['peer_device_id'] as String? ?? '',
      savedPath: json['saved_path'] as String?,
      error: json['error'] as String?,
      createdAtMs: json['created_at_ms'] as int? ?? 0,
      updatedAtMs: json['updated_at_ms'] as int? ?? 0,
    );
  }
}

class TransferInitResponse {
  const TransferInitResponse({
    required this.transfer,
    required this.receivedChunks,
    required this.missingChunks,
  });

  final TransferRecord transfer;
  final List<int> receivedChunks;
  final List<int> missingChunks;

  factory TransferInitResponse.fromJson(Map<String, dynamic> json) {
    return TransferInitResponse(
      transfer: TransferRecord.fromJson(json['transfer'] as Map<String, dynamic>),
      receivedChunks: (json['received_chunks'] as List<dynamic>? ?? [])
          .map((e) => e as int)
          .toList(),
      missingChunks: (json['missing_chunks'] as List<dynamic>? ?? [])
          .map((e) => e as int)
          .toList(),
    );
  }
}

class ChunkUploadAck {
  const ChunkUploadAck({
    required this.transferId,
    required this.chunkIndex,
    required this.bytesTransferred,
    required this.totalChunks,
    required this.completedChunks,
  });

  final String transferId;
  final int chunkIndex;
  final int bytesTransferred;
  final int totalChunks;
  final int completedChunks;

  factory ChunkUploadAck.fromJson(Map<String, dynamic> json) {
    return ChunkUploadAck(
      transferId: json['transfer_id'] as String,
      chunkIndex: json['chunk_index'] as int,
      bytesTransferred: json['bytes_transferred'] as int,
      totalChunks: json['total_chunks'] as int,
      completedChunks: json['completed_chunks'] as int,
    );
  }
}
