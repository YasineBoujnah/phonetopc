import 'package:material_ui/material_ui.dart';

import 'services/storage_service.dart';
import 'services/transport_service.dart';
import 'state/app_controller.dart';
import 'ui/app_theme.dart';
import 'ui/home_shell.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final storage = await StorageService.open();
  final controller = AppController(
    storage: storage,
    transport: TransportService(),
  );
  await controller.initialize();
  runApp(LanLinkApp(controller: controller));
}

class LanLinkApp extends StatelessWidget {
  const LanLinkApp({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'LANLink',
      debugShowCheckedModeBanner: false,
      theme: LanLinkTheme.light(),
      darkTheme: LanLinkTheme.dark(),
      home: HomeShell(controller: controller),
    );
  }
}
