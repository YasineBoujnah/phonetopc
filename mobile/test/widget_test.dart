import 'package:flutter_test/flutter_test.dart';
import 'package:lanlink/main.dart';
import 'package:lanlink/services/storage_service.dart';
import 'package:lanlink/services/transport_service.dart';
import 'package:lanlink/state/app_controller.dart';
import 'package:shared_preferences/shared_preferences.dart';

void main() {
  testWidgets('LANLink shell renders navigation tabs', (tester) async {
    SharedPreferences.setMockInitialValues({});
    final storage = await StorageService.open(enableSqlite: false);
    final controller = AppController(
      storage: storage,
      transport: TransportService(),
    );

    await tester.pumpWidget(LanLinkApp(controller: controller));
    expect(find.text('LANLink'), findsOneWidget);
    expect(find.text('Pair'), findsOneWidget);
    expect(find.text('Feed'), findsOneWidget);
    expect(find.text('Files'), findsOneWidget);
    expect(find.text('Clipboard'), findsOneWidget);
  });
}
