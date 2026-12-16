// One session from end to end, against a k0 that is running: let in with a code, opened, asked
// something and answered. `docs/mobile/README.md` says how to start a k0 of its own for it.
//
//   flutter test integration_test/live_test.dart -d <device> \
//     --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE=K0-XXX-XXX
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/main.dart' as app;
import 'package:k0_mobile/net.dart';
import 'package:material_ui/material_ui.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  Future<void> until(WidgetTester t, Finder what) async {
    for (var n = 0; n < 100; n++) {
      await t.pump(const Duration(milliseconds: 100));
      if (what.evaluate().isNotEmpty) return;
    }
    final seen = find.byType(Text).evaluate().map((e) => (e.widget as Text).data).join(' / ');
    fail('not there: $what. On screen: $seen');
  }

  testWidgets('a live session is read and answered', (t) async {
    await Mac().forget(); // as on a device never connected before
    await app.main();
    await until(t, find.text('Connect'));
    final fields = find.byType(TextField);
    await t.enterText(fields.first, address);
    await t.enterText(fields.last, code);
    await t.tap(find.text('Connect'));
    await until(t, find.textContaining('Try-The-Phone'));
    await t.tap(find.textContaining('Try-The-Phone'));
    await until(t, find.textContaining('· turn'));
    await t.enterText(find.byType(TextField), 'question');
    await t.tap(find.text('Send'));
    await until(t, find.text('Red'));
    await t.tap(find.text('Red'));
    await until(t, find.text('✓ Red'));
    await until(t, find.textContaining('yes {"Which colour?":"Red"}'));
  });
}
