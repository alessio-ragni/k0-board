// The iPhone's own voice, the one the car uses: k0 says a whole sentence and then listens, which it does
// only when the last of the sound has been played. What it says of the sound is in the Mac's
// `logs/mobile.log` (`scripts/mobile-trial/run.sh sound <simulator or iPhone>`).
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/core.dart';
import 'package:k0_mobile/door.dart';
import 'package:k0_mobile/drive.dart';
import 'package:k0_mobile/look.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:material_ui/material_ui.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('it speaks, all of it, and then listens', (t) async {
    await loadCore();
    final mac = Mac();
    await mac.forget();
    await mac.pair(address, code, 'Sound', 'iphone');
    final k0 = K0(mac), d = Driver.of(k0);
    await t.pumpWidget(
      MaterialApp(
        theme: theme(Brightness.light),
        home: Scaffold(
          body: DriveMode(k0, lock: Lock(k0), driver: d),
        ),
      ),
    );
    Future<void> until(bool Function() what, String why) async {
      for (var n = 0; n < 600; n++) {
        await t.pump(const Duration(milliseconds: 50));
        if (what()) return;
      }
      fail('$why: ${d.screen.value}');
    }

    var loudest = 0.0;
    d.level.addListener(() => loudest = d.level.value > loudest ? d.level.value : loudest);
    bool cells() =>
        (d.screen.value['cells'] as List?)?.any((c) => (c as Map)['x'] == 'approve' && c['badge'] != 0) ?? false;
    await until(cells, 'the groups');
    d.tap('group', 'approve');
    await until(() => (d.screen.value['rows'] as List?)?.isNotEmpty ?? false, 'the list');
    d.tap('item', '${((d.screen.value['rows'] as List).first as Map)['x']}');
    // A simulator does not take k0's voice out of what the Mac's microphone hears: it may stop because it
    // heard itself, notice, and say it all again.
    var took = Duration.zero;
    for (var n = 0; n < 2 && took < const Duration(seconds: 2); n++) {
      await until(() => d.screen.value['mode'] == 'speaking', 'it speaks');
      final began = DateTime.now();
      await until(() => d.screen.value['mode'] == 'listening', 'it has said it, and listens');
      took = DateTime.now().difference(began);
    }
    debugPrint('it spoke for ${took.inMilliseconds} ms, the microphone heard up to ${loudest.toStringAsFixed(2)}');
    expect(took, greaterThan(const Duration(seconds: 2)), reason: 'a sentence is not said in less');
    d.tap('stop');
    await until(() => d.screen.value['kind'] == 'home', 'home');
    await t.pumpWidget(const SizedBox());
  }, timeout: const Timeout(Duration(minutes: 3)));
}
