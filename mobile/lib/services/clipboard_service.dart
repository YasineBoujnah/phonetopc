import 'package:flutter/services.dart';

import '../models/device.dart';
import '../models/message_item.dart';
import 'transport_service.dart';

class ClipboardService {
  ClipboardService(this._transport);

  final TransportService _transport;

  Future<ClipboardSnapshot> pushLocalClipboard(
    PairedDesktop desktop, {
    required String deviceName,
  }) async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text ?? '';
    return _transport.pushClipboard(desktop, text, sourceName: deviceName);
  }

  Future<ClipboardSnapshot> pushText(
    PairedDesktop desktop,
    String text, {
    required String deviceName,
  }) {
    return _transport.pushClipboard(desktop, text, sourceName: deviceName);
  }

  Future<ClipboardSnapshot> pullToLocalClipboard(PairedDesktop desktop) async {
    final snap = await _transport.fetchClipboard(desktop);
    if (snap.text.isNotEmpty) {
      await Clipboard.setData(ClipboardData(text: snap.text));
    }
    return snap;
  }
}
