// What is said survives a Mac that does not answer and an app that is closed, and comes back written
// down, with Whisper on a k0 of its own (`scripts/mobile-trial/run.sh`). The sound comes from
// K0_SOUND: 16-bit mono at 16 kHz, served by the Mac.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:k0_mobile/recording.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');
const sound = String.fromEnvironment('K0_SOUND');

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  // Real files and a real network: outside the test's own clock.
  testWidgets(
    'nothing said is lost',
    (t) => t.runAsync(() async {
      final mac = Mac();
      await mac.forget();
      await mac.pair(address, code, 'Voice trial', 'android');
      final pcm = (await http.get(Uri.parse(sound))).bodyBytes;
      expect(pcm.length, greaterThan(rate * 2 * 10), reason: 'ten seconds at least');

      // Said while the Mac does not answer: kept on the phone.
      mac.address = 'http://127.0.0.1:1';
      final first = Recordings(mac);
      await first.load();
      final r = first.begin('a-session');
      for (var at = 0; at < pcm.length; at += 6400) {
        await first.add(r, Uint8List.sublistView(pcm, at, (at + 6400).clamp(0, pcm.length)));
      }
      Object? away;
      try {
        await first.push(r);
      } on Away catch (e) {
        away = e;
      }
      expect(away, isA<Away>(), reason: 'the Mac does not answer, and the push says so');
      expect(await first.length(r), pcm.length);

      // The app is closed and opened again: the recording is still there.
      final again = Recordings(mac);
      await again.load();
      final kept = again.waiting.singleWhere((w) => w.id == r.id);
      expect(kept.open, isFalse);

      // The Mac is back: half of it goes, then the line drops, then the rest goes from where it was.
      mac.address = address;
      await again.push(kept);
      expect(kept.sent, pcm.length);
      kept.sent = pcm.length ~/ 3; // as if the phone believed less had arrived: what is there is not kept twice
      final said = await again.finish(kept);
      expect(said.toLowerCase(), contains('pagamento'));
      expect(again.waiting.where((w) => w.id == r.id), isEmpty, reason: 'gone from the phone once written');

      // What is written survives the app being closed.
      final k0 = K0(mac)..drafts['a-session'] = 'Half a thought';
      k0.keepDrafts();
      await Future<void>.delayed(const Duration(seconds: 1));
      final reopened = K0(mac);
      await reopened.start();
      expect(reopened.drafts['a-session'], 'Half a thought');
    }),
  );
}
