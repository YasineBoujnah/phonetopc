import 'package:material_ui/material_ui.dart';

import '../../models/protocol.dart';

class ConnectionBadge extends StatelessWidget {
  const ConnectionBadge({
    super.key,
    required this.connected,
    required this.mode,
    this.deviceName,
  });

  final bool connected;
  final TransportMode? mode;
  final String? deviceName;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final bg = connected ? colors.primaryContainer : colors.surfaceContainerHighest;
    final fg = connected ? colors.onPrimaryContainer : colors.onSurfaceVariant;
    final icon = mode == TransportMode.usb ? Icons.usb : Icons.wifi;
    final label = connected
        ? '${mode == TransportMode.usb ? "USB" : "Wi-Fi"} · ${deviceName ?? "Desktop"}'
        : 'Not connected';

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(20),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 15, color: fg),
          const SizedBox(width: 6),
          Text(
            label,
            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: fg),
          ),
        ],
      ),
    );
  }
}
