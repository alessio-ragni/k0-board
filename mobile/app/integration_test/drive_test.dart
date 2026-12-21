// A drive, without a car: k0 in its driving mode, what is said to it by the Mac's own voices, written
// down by a real Whisper, answered by a real Claude (`scripts/mobile-trial/run.sh drive <device>`).
// It says how long each answer took from the end of the phrase, and takes a picture of each screen.
import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/core.dart';
import 'package:k0_mobile/door.dart';
import 'package:k0_mobile/drive.dart';
import 'package:k0_mobile/look.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:material_ui/material_ui.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');

/// A microphone in a car: a steady noise, and on top of it what is said.
class _Car {
  final _out = StreamController<Uint8List>.broadcast();
  final _noise = math.Random(1);
  Uint8List _saying = Uint8List(0);
  int _at = 0;
  late final Timer _t = Timer.periodic(const Duration(milliseconds: 50), (_) => _piece());
  DateTime ended = DateTime.now();

  Stream<Uint8List> get sound => _out.stream;
  void start() => _t.isActive;
  void stop() => _t.cancel();

  void _piece() {
    const n = 800;
    final piece = ByteData(n * 2), said = ByteData.sublistView(_saying);
    for (var i = 0; i < n; i++) {
      var v = _noise.nextInt(500) - 250;
      if (_at + 1 < _saying.length) {
        v += said.getInt16(_at, Endian.little);
        _at += 2;
        ended = DateTime.now();
      }
      piece.setInt16(i * 2, v.clamp(-32768, 32767), Endian.little);
    }
    _out.add(piece.buffer.asUint8List());
  }

  Future<void> say(String lang, String words) async {
    _saying = (await http.get(Uri.parse('http://127.0.0.1:4332/$lang/${Uri.encodeComponent(words)}'))).bodyBytes;
    _at = 0;
    ended = DateTime.now().add(const Duration(minutes: 1));
  }
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('a drive', (t) async {
    final told = <(DateTime, String, String)>[];
    final car = _Car()..start();
    await loadCore();
    final mac = Mac();
    await mac.forget();
    await mac.pair(address, code, 'Drive', 'android');
    final k0 = K0(mac);
    final d = Here(
      mac,
      sound: car.sound,
      heard: (text) => debugPrint('  written ${DateTime.now().difference(car.ended).inMilliseconds} ms after: “$text”'),
      // As long as it would take to say it, up to a point: a drive is long enough already.
      voice: (text, lang) async {
        told.add((DateTime.now(), lang, text));
        debugPrint('k0 [$lang] $text');
        await Future<void>.delayed(Duration(milliseconds: (text.length * 40).clamp(400, 5000)));
      },
    );
    await t.pumpWidget(
      MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: theme(Brightness.light),
        darkTheme: theme(Brightness.dark),
        home: Scaffold(
          body: SafeArea(
            child: DriveMode(k0, lock: Lock(k0), driver: d),
          ),
        ),
      ),
    );
    await binding.convertFlutterSurfaceToImage();

    Future<void> until(bool Function() what, String why, [int seconds = 30]) async {
      for (var n = 0; n < seconds * 20; n++) {
        await t.pump(const Duration(milliseconds: 50));
        if (what()) return;
      }
      fail('$why. On screen: ${d.screen.value}. Said: ${told.map((x) => x.$3).join(' | ')}');
    }

    String mode() => '${d.screen.value['mode'] ?? d.screen.value['kind']}';
    Future<void> shot(String name) async {
      await t.pump(const Duration(milliseconds: 100));
      await binding.takeScreenshot('drive-$name');
    }

    // Says it when k0 listens (or over it), and gives back what k0 answered and in how long.
    Future<(String, String)> say(String lang, String words, {bool over = false}) async {
      await until(() => mode() == (over ? 'speaking' : 'listening'), 'k0 does not listen, for “$words”');
      final before = told.length;
      debugPrint('me [$lang] $words${over ? ' (over k0)' : ''}');
      await car.say(lang, words);
      await until(() => told.length > before, 'no answer to “$words”');
      final (at, l, text) = told[before];
      debugPrint('  answered in ${at.difference(car.ended).inMilliseconds} ms');
      return (l, text);
    }

    Future<void> tap(String words) async {
      await until(() => find.text(words).evaluate().isNotEmpty, 'nothing says “$words”');
      await t.tap(find.text(words).first);
      await t.pump(const Duration(milliseconds: 100));
    }

    Finder cell(String action) => find.byWidgetPredicate(
      (w) =>
          w is Text &&
          (d.screen.value['cells'] as List?)?.any((c) => (c as Map)['x'] == action && c['label'] == w.data) == true,
    );

    await until(() => mode() == 'home', 'the first screen');
    await until(() => cell('approve').evaluate().isNotEmpty, 'the groups');
    await Future<void>.delayed(const Duration(seconds: 4));
    await shot('1-home');
    expect(told, isEmpty, reason: 'nothing is said until something is pressed');
    await t.tap(cell('approve').first);
    await t.pump(const Duration(milliseconds: 200));
    await shot('2-list');

    // The plan: asked about in Italian, approved by a yes that is a yes.
    await tap('Tab Bar Colours');
    await until(() => mode() == 'speaking', 'k0 speaks');
    await shot('3-speaking');
    var (lang, said) = await say('it', 'Aspetta, spiegami in due parole che cosa cambia questo piano', over: true);
    expect(lang, 'it', reason: 'it answers in the language it was spoken to in: $said');
    await until(() => mode() == 'listening', 'listens again');
    await shot('4-listening');
    (lang, said) = await say('it', 'Mah, sì, direi che mi sembra buono, approvalo pure');
    expect(said, 'È un sì?', reason: 'Claude approves nothing by itself');
    (_, said) = await say('it', 'Sì');
    expect(said, startsWith('Approvato'));

    // A question, in English, by its number and in one's own words.
    await until(() => mode() == 'home', 'back to the first screen');
    await t.tap(cell('answer').first);
    await t.pump(const Duration(milliseconds: 200));
    await tap('Native Board');
    (lang, said) = await say('en', 'Hold on, can you tell me what the options are again?', over: true);
    expect(lang, 'en');
    await until(() => mode() == 'listening', 'listens');
    await tap(((d.screen.value['buttons'] as List).first as Map)['label'] as String);
    await shot('5-choices');
    await tap('Back');
    for (var n = 0; n < 4 && !told.last.$3.startsWith('Sent'); n++) {
      (_, said) = await say('en', n.isEven ? 'The first one' : 'Whatever you think is best, but keep it simple');
    }
    expect(told.last.$3, startsWith('Sent'));

    // A story said whole.
    await until(() => mode() == 'home', 'back to the first screen');
    await tap('Talk');
    (_, said) = await say(
      'it',
      'Nuova storia. Nel repository site i link del piè di pagina non funzionano dal telefono',
    );
    expect(said, contains('in site'), reason: said);
    (_, said) = await say('it', 'Sì');
    expect(said, contains('board'));

    // Continuous, and enough.
    await until(() => mode() == 'home', 'back to the first screen');
    await tap(((d.screen.value['right']) as Map)['label'] as String);
    await until(() => told.last.$3.contains('Refund Flow'), 'Continuous goes by itself', 40);
    await until(() => mode() == 'speaking', 'k0 speaks');
    debugPrint('me [it] Basta (over k0)');
    await car.say('it', 'Basta');
    await until(() => mode() == 'home', 'a stop stops it');
    await until(() => mode() == 'home' && (d.screen.value['right'] as Map)['on'] == false, 'and turns Continuous off');
    final quiet = told.length;
    for (var n = 0; n < 160; n++) {
      await t.pump(const Duration(milliseconds: 50));
    }
    expect(told.length, quiet, reason: 'eight seconds later it has said nothing');
    await shot('6-quiet');
    t.platformDispatcher.platformBrightnessTestValue = Brightness.dark;
    await t.pump(const Duration(milliseconds: 600));
    await shot('7-dark');
    await tap('Parla');
    await until(() => mode() == 'listening', 'listens');
    await shot('8-dark-listening');
    await tap('Stop');
    t.platformDispatcher.clearPlatformBrightnessTestValue();

    // The device's own voice, once: it is there, in both languages, and says when it has finished.
    for (final (l, words) in [('it', 'Tutto a posto.'), ('en', 'All good.')]) {
      await const MethodChannel('k0/voice').invokeMethod<void>('speak', {'text': words, 'lang': l});
    }
    await t.pumpWidget(const SizedBox());
    car.stop();
  }, timeout: const Timeout(Duration(minutes: 8)));
}
