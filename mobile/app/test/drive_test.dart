import 'package:flutter_test/flutter_test.dart';
import 'package:k0_mobile/door.dart';
import 'package:k0_mobile/drive.dart';
import 'package:k0_mobile/look.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:material_ui/material_ui.dart';

class _Fake extends Driver {
  final did = <String>[];
  @override
  void start() => did.add('start');
  @override
  void stop() => did.add('stop');
  @override
  void look() => did.add('look');
  @override
  void tap(String action, [String x = '']) => did.add('$action $x'.trim());
}

const _cont = {'action': 'continuous', 'label': 'Continua', 'on': true};
const _screens = <String, Json>{
  'home': {
    'kind': 'home',
    'title': 'k0',
    'left': {'action': 'talk', 'label': 'Parla'},
    'right': _cont,
    'cells': [
      {'action': 'new', 'label': 'Nuova storia', 'tint': 'grey', 'badge': 0},
      {'action': 'group', 'x': 'approve', 'label': 'Da approvare', 'tint': 'approve', 'badge': 2},
      {'action': 'group', 'x': 'answer', 'label': 'Da rispondere', 'tint': 'ask', 'badge': 1},
      {'action': 'group', 'x': 'finished', 'label': 'Hanno finito', 'tint': 'turn', 'badge': 12},
    ],
  },
  'voice': {
    'kind': 'voice',
    'title': 'A very long name of a session that goes on · a-long-repository',
    'mode': 'listening',
    'left': {'action': 'home', 'label': 'Home'},
    'right': _cont,
    'buttons': [
      {'action': 'choices', 'label': 'Mostra scelte'},
      {'action': 'later', 'label': 'Dopo'},
    ],
  },
  'choices': {
    'kind': 'choices',
    'title': 'Scegline una o più',
    'left': {'action': 'back', 'label': 'Indietro'},
    'right': {'action': 'send', 'label': 'Invia', 'off': true},
    'rows': [
      {'action': 'pick', 'x': '0', 'number': 1, 'title': 'Stato e tempo', 'on': true},
      {'action': 'else', 'title': 'Qualcos’altro', 'mic': true},
    ],
  },
  'away': {
    'kind': 'away',
    'title': 'Il tuo Mac non risponde',
    'about': 'Non è stato inviato niente.',
    'again': 'Riprova',
  },
};

void main() {
  for (final (name, size) in [
    ('phone', const Size(390, 760)),
    ('phone on its side', const Size(800, 360)),
    ('tablet', const Size(1280, 800)),
    ('a small phone', const Size(320, 540)),
  ]) {
    testWidgets('$name: every screen fits, and what is pressed is told', (t) async {
      t.view
        ..physicalSize = size
        ..devicePixelRatio = 1;
      addTearDown(t.view.reset);
      final fake = _Fake(), k0 = K0(Mac());
      Future<void> show(String screen) async {
        fake.screen.value = _screens[screen]!;
        await t.pump(const Duration(milliseconds: 100));
        expect(t.takeException(), isNull, reason: '$screen on $name');
      }

      await t.pumpWidget(
        MaterialApp(
          theme: theme(Brightness.dark),
          home: Scaffold(
            body: DriveMode(k0, lock: Lock(k0), driver: fake),
          ),
        ),
      );
      await show('home');
      await t.tap(find.text('Da approvare'));
      await t.tap(find.text('Continua'));
      await show('voice');
      await t.tap(find.bySemanticsLabel('Speak'));
      await t.tap(find.text('Dopo'));
      await show('choices');
      await t.tap(find.text('Stato e tempo'));
      await t.tap(find.text('Invia'), warnIfMissed: false); // nothing picked: it does nothing
      await show('away');
      await t.tap(find.text('Riprova'));
      expect(fake.did, ['start', 'group approve', 'continuous', 'hush', 'later', 'pick 0', 'look']);
      await t.pumpWidget(const SizedBox());
      expect(fake.did.last, 'stop');
    });
  }
}
