import 'package:material_ui/material_ui.dart';

import '../state/app_controller.dart';
import 'screens/clipboard_screen.dart';
import 'screens/feed_screen.dart';
import 'screens/pairing_screen.dart';
import 'screens/transfers_screen.dart';
import 'widgets/connection_badge.dart';

class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.controller});

  final AppController controller;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  int _index = 0;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final c = widget.controller;
        final pages = [
          PairingScreen(controller: c),
          FeedScreen(controller: c),
          TransfersScreen(controller: c),
          ClipboardScreen(controller: c),
        ];

        return Scaffold(
          appBar: AppBar(
            title: const Text('LANLink'),
            actions: [
              Padding(
                padding: const EdgeInsets.only(right: 12),
                child: ConnectionBadge(
                  connected: c.connected,
                  mode: c.pairedDesktop?.mode,
                  deviceName: c.pairedDesktop?.serverDeviceName,
                ),
              ),
            ],
          ),
          body: Column(
            children: [
              if (c.busy) const LinearProgressIndicator(),
              if (c.errorMessage != null)
                MaterialBanner(
                  content: Text(c.errorMessage!),
                  actions: [
                    TextButton(
                      onPressed: () {
                        c.errorMessage = null;
                        c.syncAll();
                      },
                      child: const Text('Retry'),
                    ),
                  ],
                ),
              Expanded(child: pages[_index]),
            ],
          ),
          bottomNavigationBar: NavigationBar(
            selectedIndex: _index,
            onDestinationSelected: (i) => setState(() => _index = i),
            destinations: const [
              NavigationDestination(icon: Icon(Icons.link), label: 'Pair'),
              NavigationDestination(icon: Icon(Icons.chat_bubble_outline), label: 'Feed'),
              NavigationDestination(icon: Icon(Icons.swap_vert), label: 'Files'),
              NavigationDestination(icon: Icon(Icons.content_paste), label: 'Clipboard'),
            ],
          ),
        );
      },
    );
  }
}
