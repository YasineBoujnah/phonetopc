import 'package:material_ui/material_ui.dart';

import '../../models/protocol.dart';
import '../../state/app_controller.dart';

class PairingScreen extends StatefulWidget {
  const PairingScreen({super.key, required this.controller});

  final AppController controller;

  @override
  State<PairingScreen> createState() => _PairingScreenState();
}

class _PairingScreenState extends State<PairingScreen> {
  final _hostCtrl = TextEditingController(text: usbLoopbackHost);
  final _portCtrl = TextEditingController(text: '$defaultPort');
  final _pinCtrl = TextEditingController();
  final _qrCtrl = TextEditingController();
  final _fpCtrl = TextEditingController();
  bool _usbMode = true;

  @override
  void dispose() {
    _hostCtrl.dispose();
    _portCtrl.dispose();
    _pinCtrl.dispose();
    _qrCtrl.dispose();
    _fpCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final desktop = c.pairedDesktop;
    final usbServer = c.usbDetectedServer;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        if (desktop != null)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      const Icon(Icons.devices),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          desktop.serverDeviceName,
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                      ),
                      TextButton(
                        onPressed: c.busy ? null : c.unpair,
                        child: const Text('Unpair'),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Text('${desktop.baseUrl} (${desktop.mode.name.toUpperCase()})'),
                  if (desktop.certFingerprintSha256 != null) ...[
                    const SizedBox(height: 6),
                    Text(
                      'Pinned TLS SHA-256: ${desktop.certFingerprintSha256}',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                  const SizedBox(height: 10),
                  FilledButton.icon(
                    onPressed: c.busy ? null : c.syncAll,
                    icon: const Icon(Icons.sync),
                    label: const Text('Reconnect & Sync'),
                  ),
                ],
              ),
            ),
          ),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Icon(Icons.usb),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        usbServer != null
                            ? 'USB tunnel detected: ${usbServer.deviceName}'
                            : 'USB ADB loopback (127.0.0.1:$defaultPort)',
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                    ),
                    TextButton(
                      onPressed: c.detectUsbLoopback,
                      child: const Text('Probe'),
                    ),
                  ],
                ),
                const SizedBox(height: 4),
                Text(
                  usbServer != null
                      ? 'Ready for zero-router plaintext transfer over USB cable.'
                      : 'Run `adb reverse tcp:53317 tcp:53317` on desktop, then tap Probe.',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
                if (usbServer != null) ...[
                  const SizedBox(height: 8),
                  OutlinedButton(
                    onPressed: () {
                      setState(() {
                        _usbMode = true;
                        _hostCtrl.text = usbLoopbackHost;
                        _portCtrl.text = '${usbServer.port}';
                      });
                    },
                    child: const Text('Use Detected USB Tunnel'),
                  ),
                ],
              ],
            ),
          ),
        ),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Pair via 6-Digit PIN',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 12),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: const Text('USB Loopback Mode (no TLS)'),
                  subtitle: Text(
                    _usbMode
                        ? 'Connects to 127.0.0.1 via ADB reverse'
                        : 'Wi-Fi mode uses TLS with SHA-256 fingerprint pinning',
                  ),
                  value: _usbMode,
                  onChanged: (v) {
                    setState(() {
                      _usbMode = v;
                      if (v) _hostCtrl.text = usbLoopbackHost;
                    });
                  },
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(
                      flex: 2,
                      child: TextField(
                        controller: _hostCtrl,
                        decoration: const InputDecoration(labelText: 'Host / IP'),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: TextField(
                        controller: _portCtrl,
                        keyboardType: TextInputType.number,
                        decoration: const InputDecoration(labelText: 'Port'),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 10),
                TextField(
                  controller: _pinCtrl,
                  keyboardType: TextInputType.number,
                  maxLength: 6,
                  decoration: const InputDecoration(labelText: '6-digit Pairing PIN'),
                ),
                if (!_usbMode) ...[
                  const SizedBox(height: 8),
                  TextField(
                    controller: _fpCtrl,
                    decoration: const InputDecoration(
                      labelText: 'TLS Cert SHA-256 Fingerprint (hex)',
                    ),
                  ),
                ],
                const SizedBox(height: 12),
                SizedBox(
                  width: double.infinity,
                  child: FilledButton.icon(
                    onPressed: c.busy
                        ? null
                        : () => c.pairManual(
                              host: _hostCtrl.text,
                              port: int.tryParse(_portCtrl.text) ?? defaultPort,
                              pin: _pinCtrl.text,
                              useTls: !_usbMode,
                              mode: _usbMode ? TransportMode.usb : TransportMode.wifi,
                              pinnedFingerprint: _fpCtrl.text.trim().isEmpty
                                  ? null
                                  : _fpCtrl.text.trim(),
                            ),
                    icon: const Icon(Icons.link),
                    label: const Text('Pair Desktop'),
                  ),
                ),
              ],
            ),
          ),
        ),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Pair via QR Payload URI',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 8),
                TextField(
                  controller: _qrCtrl,
                  maxLines: 2,
                  decoration: const InputDecoration(
                    hintText: 'lanlink://pair?v=1&host=...&port=53317&pin=...',
                  ),
                ),
                const SizedBox(height: 10),
                SizedBox(
                  width: double.infinity,
                  child: OutlinedButton.icon(
                    onPressed: c.busy
                        ? null
                        : () => c.pairWithQrUri(_qrCtrl.text),
                    icon: const Icon(Icons.qr_code_2),
                    label: const Text('Pair from URI'),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
