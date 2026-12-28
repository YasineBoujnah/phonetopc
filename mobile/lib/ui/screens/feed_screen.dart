import 'package:material_ui/material_ui.dart';

import '../../models/protocol.dart';
import '../../state/app_controller.dart';

class FeedScreen extends StatefulWidget {
  const FeedScreen({super.key, required this.controller});

  final AppController controller;

  @override
  State<FeedScreen> createState() => _FeedScreenState();
}

class _FeedScreenState extends State<FeedScreen> {
  final _ctrl = TextEditingController();
  MessageKind _kind = MessageKind.message;

  @override
  void dispose() {
    _ctrl.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _ctrl.text.trim();
    if (text.isEmpty) return;
    _ctrl.clear();
    await widget.controller.sendMessage(text, kind: _kind);
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final items = c.messages.reversed.toList();

    return Column(
      children: [
        Expanded(
          child: items.isEmpty
              ? const Center(child: Text('No messages or notes yet.'))
              : ListView.builder(
                  padding: const EdgeInsets.all(16),
                  reverse: true,
                  itemCount: items.length,
                  itemBuilder: (context, index) {
                    final m = items[index];
                    final isMine = m.senderDeviceId == c.deviceId;
                    return Align(
                      alignment:
                          isMine ? Alignment.centerRight : Alignment.centerLeft,
                      child: Card(
                        color: isMine
                            ? Theme.of(context).colorScheme.primaryContainer
                            : Theme.of(context).colorScheme.surfaceContainerHigh,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 14,
                            vertical: 10,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                '${m.senderName} · ${m.kind.name}',
                                style: Theme.of(context).textTheme.labelSmall,
                              ),
                              const SizedBox(height: 4),
                              SelectableText(m.body),
                            ],
                          ),
                        ),
                      ),
                    );
                  },
                ),
        ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
            child: Column(
              children: [
                Row(
                  children: [
                    ChoiceChip(
                      label: const Text('Message'),
                      selected: _kind == MessageKind.message,
                      onSelected: (_) => setState(() => _kind = MessageKind.message),
                    ),
                    const SizedBox(width: 6),
                    ChoiceChip(
                      label: const Text('Note'),
                      selected: _kind == MessageKind.note,
                      onSelected: (_) => setState(() => _kind = MessageKind.note),
                    ),
                    const SizedBox(width: 6),
                    ChoiceChip(
                      label: const Text('Link'),
                      selected: _kind == MessageKind.link,
                      onSelected: (_) => setState(() => _kind = MessageKind.link),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _ctrl,
                        decoration: const InputDecoration(
                          hintText: 'Send message or quick note to desktop...',
                        ),
                        onSubmitted: (_) => _send(),
                      ),
                    ),
                    const SizedBox(width: 8),
                    IconButton.filled(
                      onPressed: c.pairedDesktop == null || c.busy ? null : _send,
                      icon: const Icon(Icons.send),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
