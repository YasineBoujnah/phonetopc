import 'package:material_ui/material_ui.dart';

import '../../models/protocol.dart';
import '../../state/app_controller.dart';

class TransfersScreen extends StatelessWidget {
  const TransfersScreen({super.key, required this.controller});

  final AppController controller;

  String _fmtBytes(int bytes) {
    if (bytes < 1024) return '$bytes B';
    if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KB';
    return '${(bytes / (1024 * 1024)).toStringAsFixed(2)} MB';
  }

  @override
  Widget build(BuildContext context) {
    final c = controller;
    final items = c.transferItems;

    return Scaffold(
      body: items.isEmpty
          ? const Center(
              child: Text('Tap "Send Files" to upload with chunked SHA-256 verification.'),
            )
          : ListView.builder(
              padding: const EdgeInsets.all(16),
              itemCount: items.length,
              itemBuilder: (context, idx) {
                final tr = items[idx];
                final pct = (tr.progress * 100).round();
                final isDownloadable = tr.direction == TransferDirection.download &&
                    tr.status == TransferStatus.completed;
                final localSaved = c.localPathFor(tr.id);
                final isCancellable = tr.status == TransferStatus.pending ||
                    tr.status == TransferStatus.active ||
                    tr.status == TransferStatus.paused;

                return Card(
                  child: Padding(
                    padding: const EdgeInsets.all(14),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Icon(
                              tr.direction == TransferDirection.upload
                                  ? Icons.upload_file
                                  : Icons.download,
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: Text(
                                tr.fileName,
                                style: Theme.of(context).textTheme.titleSmall,
                                overflow: TextOverflow.ellipsis,
                              ),
                            ),
                            Text('$pct%'),
                          ],
                        ),
                        const SizedBox(height: 8),
                        LinearProgressIndicator(value: tr.progress),
                        const SizedBox(height: 8),
                        Text(
                          '${_fmtBytes(tr.bytesTransferred)} / ${_fmtBytes(tr.fileSize)} · ${tr.status.name}'
                          '${tr.isVerified ? " · SHA-256 verified" : ""}',
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                        if (localSaved != null) ...[
                          const SizedBox(height: 4),
                          Text(
                            'Saved to Downloads/LANLink/${tr.fileName}',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                        ],
                        if (tr.error != null) ...[
                          const SizedBox(height: 4),
                          Text(
                            tr.error!,
                            style: TextStyle(
                              fontSize: 12,
                              color: Theme.of(context).colorScheme.error,
                            ),
                          ),
                        ],
                        const SizedBox(height: 8),
                        Wrap(
                          spacing: 8,
                          children: [
                            if (localSaved != null)
                              FilledButton.icon(
                                onPressed: c.busy
                                    ? null
                                    : () => c.openDownloadedTransfer(tr),
                                icon: const Icon(Icons.open_in_new),
                                label: const Text('Open'),
                              ),
                            if (isDownloadable)
                              OutlinedButton.icon(
                                onPressed: c.busy
                                    ? null
                                    : () => c.downloadTransfer(tr),
                                icon: const Icon(Icons.download_for_offline),
                                label: Text(localSaved != null ? 'Re-download' : 'Download'),
                              ),
                            if (isCancellable)
                              TextButton.icon(
                                onPressed: c.busy
                                    ? null
                                    : () => c.cancelTransfer(tr.id),
                                icon: const Icon(Icons.cancel_outlined),
                                label: const Text('Cancel'),
                              ),
                          ],
                        ),
                      ],
                    ),
                  ),
                );
              },
            ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: c.pairedDesktop == null || c.busy ? null : c.pickAndUploadFiles,
        icon: const Icon(Icons.attach_file),
        label: const Text('Send Files'),
      ),
    );
  }
}
