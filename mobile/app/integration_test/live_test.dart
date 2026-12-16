// One session from end to end, against a k0 that is running: let in with a code, opened, asked
// something and answered. `docs/mobile/README.md` says how to start a k0 of its own for it, with the
// stand-in Claude, whose word "question" makes it ask which colour.
//
//   flutter test integration_test/live_test.dart -d <device> \
//     --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE=K0-XXX-XXX
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/core.dart';
import 'package:k0_mobile/main.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:material_ui/material_ui.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');
const title = String.fromEnvironment('K0_STORY', defaultValue: 'Try-The-Phone');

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
    await loadCore();
    final mac = Mac();
    await mac.forget(); // as on a device never connected before
    final k0 = K0(mac);
    await t.pumpWidget(App(k0, locked: false));
    await until(t, find.text('Connect to your Mac'));
    await k0.pair(address, code);
    await until(t, find.text(title));
    await t.tap(find.text(title));
    await until(t, find.text('Write to Claude'));
    await t.enterText(find.byType(TextField), 'question');
    await t.pump();
    await t.tap(find.text('Send'));
    await until(t, find.text('Blue'));
    await t.ensureVisible(find.text('Blue'));
    await t.tap(find.text('Blue'));
    await t.pump();
    await t.tap(find.text('Answer').last);
    await until(t, find.textContaining('yes {"Which colour?":"Blue"}', findRichText: true));
    expect(find.text('Your turn'), findsWidgets);
  });
}
