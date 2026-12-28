import 'package:material_ui/material_ui.dart';

import '../../state/app_controller.dart';

class ClipboardScreen extends StatefulWidget {
  const ClipboardScreen({super.key, required this.controller});

  final AppController controller;

  @override
  State<ClipboardScreen> createState() => _ClipboardScreenState();
}

class _ClipboardScreenState extends State<ClipboardScreen> {
  final _draftCtrl = TextEditingController();

  @override
  void dispose() {
    _draftCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final snap = c.latestClipboard;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Row(
          children: [
            Expanded(
              child: FilledButton.icon(
                onPressed: c.pairedDesktop == null || c.busy
                    ? null
                    : c.pushClipboardFromDevice,
                icon: const Icon(Icons.upload),
                label: const Text('Send Phone Clipboard'),
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: OutlinedButton.icon(
                onPressed: c.pairedDesktop == null || c.busy
                    ? null
                    : c.pullClipboardToDevice,
                icon: const Icon(Icons.download),
                label: const Text('Copy from PC'),
              ),
            ),
          ],
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Latest Synced Clipboard',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 8),
                SelectableText(
                  snap?.text.isNotEmpty == true
                      ? snap!.text
                      : 'Nothing synced yet.',
                ),
                if (snap != null && snap.sourceName.isNotEmpty) ...[
                  const SizedBox(height: 6),
                  Text(
                    'Source: ${snap.sourceName}',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Push Custom Text to PC Clipboard',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                const SizedBox(height: 8),
                TextField(
                  controller: _draftCtrl,
                  maxLines: 3,
                  decoration: const InputDecoration(
                    hintText: 'Paste or type text to place on desktop clipboard...',
                  ),
                ),
                const SizedBox(height: 10),
                Align(
                  alignment: Alignment.centerRight,
                  child: FilledButton(
                    onPressed: c.pairedDesktop == null || c.busy
                        ? null
                        : () {
                            final text = _draftCtrl.text;
                            _draftCtrl.clear();
                            c.pushClipboardText(text);
                          },
                    child: const Text('Push Text'),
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
