import 'protocol.dart';

class MessageItem {
  const MessageItem({
    required this.id,
    required this.senderDeviceId,
    required this.senderName,
    required this.kind,
    required this.body,
    required this.createdAtMs,
  });

  final String id;
  final String senderDeviceId;
  final String senderName;
  final MessageKind kind;
  final String body;
  final int createdAtMs;

  Map<String, dynamic> toJson() => {
        'id': id,
        'sender_device_id': senderDeviceId,
        'sender_name': senderName,
        'kind': kind.toWire(),
        'body': body,
        'created_at_ms': createdAtMs,
      };

  factory MessageItem.fromJson(Map<String, dynamic> json) {
    return MessageItem(
      id: json['id'] as String,
      senderDeviceId: json['sender_device_id'] as String? ?? '',
      senderName: json['sender_name'] as String? ?? 'Unknown',
      kind: MessageKind.fromWire(json['kind'] as String?),
      body: json['body'] as String? ?? '',
      createdAtMs: json['created_at_ms'] as int? ?? 0,
    );
  }
}

class ClipboardSnapshot {
  const ClipboardSnapshot({
    required this.text,
    required this.updatedAtMs,
    required this.sourceDeviceId,
    required this.sourceName,
  });

  final String text;
  final int updatedAtMs;
  final String sourceDeviceId;
  final String sourceName;

  factory ClipboardSnapshot.fromJson(Map<String, dynamic> json) {
    return ClipboardSnapshot(
      text: json['text'] as String? ?? '',
      updatedAtMs: json['updated_at_ms'] as int? ?? 0,
      sourceDeviceId: json['source_device_id'] as String? ?? '',
      sourceName: json['source_name'] as String? ?? '',
    );
  }
}
