// Down every screen of the app, with a picture of each, against a k0 that is running with the
// stand-in Claude (`docs/mobile/README.md`). The pictures go beside the mockup's.
//
//   flutter drive --driver test_driver/integration_test.dart --target integration_test/walk_test.dart \
//     -d <device> --dart-define=K0_ADDRESS=http://127.0.0.1:4331 --dart-define=K0_CODE=K0-XXX-XXX
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:k0_mobile/core.dart';
import 'package:k0_mobile/look.dart';
import 'package:k0_mobile/main.dart';
import 'package:k0_mobile/model.dart';
import 'package:k0_mobile/net.dart';
import 'package:k0_mobile/talk.dart' show withCommand;
import 'package:material_ui/material_ui.dart';

const address = String.fromEnvironment('K0_ADDRESS'), code = String.fromEnvironment('K0_CODE');

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('every screen', (t) async {
    Future<void> settle([int ms = 600]) async {
      for (var n = 0; n < ms ~/ 50; n++) {
        await t.pump(const Duration(milliseconds: 50));
      }
    }

    Future<void> until(Finder what) async {
      for (var n = 0; n < 120; n++) {
        await t.pump(const Duration(milliseconds: 100));
        if (what.evaluate().isNotEmpty) return;
      }
      final seen = find.byType(Text).evaluate().map((e) => (e.widget as Text).data).join(' / ');
      fail('not there: $what. On screen: $seen');
    }

    Future<void> shot(String name) async {
      await settle(400);
      await binding.takeScreenshot(name);
    }

    Future<void> tap(Finder what) async {
      await until(what);
      await t.ensureVisible(what.first);
      await settle(200);
      await t.tap(what.first);
      await settle();
    }

    await loadCore();
    final mac = Mac();
    await mac.forget();
    final k0 = K0(mac);
    await t.pumpWidget(App(k0, locked: false));
    await until(find.text('Connect to your Mac'));
    if (!kIsWeb && defaultTargetPlatform == TargetPlatform.android) await binding.convertFlutterSurfaceToImage();
    await tap(find.text('Write the code instead'));
    await shot('01-connect');
    await expectLater(k0.pair(address, 'K0-222-222'), throwsA(isA<Refused>()));
    await k0.pair(address, code);
    await until(find.textContaining('for you'));
    await shot('02-waiting');
    final wide = find.text('k0').evaluate().isEmpty;
    // On a low screen the list has scrolled, and what is at its top is not there until it goes back.
    Future<void> home() async {
      if (!wide) return tap(find.text('k0'));
      await t.drag(find.byType(ListView).first, const Offset(0, 3000));
      await settle();
      await tap(find.textContaining('Waiting'));
    }

    // Claude's words, a line of a list quoted, the list under a slash.
    await tap(find.text('Try-The-Phone'));
    await until(find.text('Write to Claude'));
    await shot('03-conversation');
    await tap(find.textContaining('and I publish the preview', findRichText: true));
    final box = find.byType(TextField);
    expect(t.widget<TextField>(box).controller!.text, '> 3. Say go and I publish the preview.\n\n');
    expect(find.text('Send'), findsNothing, reason: 'after a quoted line the big button is the microphone');
    await shot('04-quoted');
    await t.tap(box);
    await t.enterText(box, '/');
    await settle();
    expect(find.text('/k0-work'), findsOneWidget);
    await shot('05-slash');
    await t.enterText(box, 'Ask @K2');
    await settle();
    await shot('05-at');
    await tap(find.text('K2-Native-Board').last);
    expect(t.widget<TextField>(box).controller!.text, 'Ask @K2-Native-Board ');
    await t.enterText(box, '/effort h');
    await tap(find.text('high'));
    await until(wide ? find.text('Effort: High') : find.text('Write to Claude'));
    await tap(find.byIcon(Icons.expand_more));
    await shot('06-steps');
    await tap(find.text('Close'));

    // Two questions on a card, a message that waits for the answer.
    await home();
    await tap(find.text('Native-Board'));
    await until(
      find.text('Which colour?', findRichText: true).hitTestable().evaluate().isEmpty
          ? find.textContaining('Which colour?')
          : find.textContaining('Which colour?'),
    );
    await tap(find.text('Blue'));
    await shot('07-question');
    // The box of an answer is the message box: the same lists, under a slash and an at.
    final own = find.byType(TextField).first;
    await tap(own);
    await t.enterText(own, '/');
    await settle();
    expect(find.text('/k0-work'), findsOneWidget);
    expect(find.text('/effort'), findsNothing, reason: 'an answer changes no setting');
    await shot('07-slash-in-answer');
    await t.enterText(own, 'ask @Try');
    await settle();
    await shot('07-at-in-answer');
    await tap(find.text('K1-Try-The-Phone').last);
    expect(t.widget<TextField>(own).controller!.text, 'ask @K1-Try-The-Phone ');
    expect(find.text('Next question →'), findsOneWidget, reason: 'a name picked sends nothing');
    await t.enterText(find.byType(TextField).last, 'And tell me when it is done');
    await settle();
    await tap(find.text('Send'));
    await until(find.textContaining('Queued — goes after you answer', findRichText: true));
    // Answer is there only once every question has its answer.
    expect(find.text('Answer'), findsNothing);
    await tap(find.text('Next question →'));
    await tap(find.text('Large'));
    await shot('08-last-question');
    await tap(find.text('Answer'));
    await until(find.textContaining('And tell me when it is done', findRichText: true));
    await until(find.textContaining('yes {', findRichText: true));
    // The stand-in repeats what it was given: Claude is told of the name, and nothing else shows it.
    expect(find.textContaining('k0-note', findRichText: true), findsOneWidget);
    await shot('09-answered');

    // A permission, refused with a reason.
    await home();
    await tap(find.text('Refund-Flow'));
    await until(find.textContaining('Claude wants to use'));
    await shot('10-permission');
    await tap(find.byType(TextField).first);
    await t.enterText(find.byType(TextField).first, 'ask @K2');
    await settle();
    await shot('10-at-in-no');
    expect(find.text('K2-Native-Board'), findsWidgets);
    await t.enterText(find.byType(TextField).first, 'Not on a Friday');
    await settle();
    await tap(find.text('No'));
    await until(find.textContaining('no Not on a Friday', findRichText: true));

    // A plan, approved.
    await home();
    await tap(find.text('Tab-Bar-Colours'));
    await until(find.text("Go, don't ask"));
    await shot('11-plan');
    await tap(find.text('Go, edits allowed'));
    await until(find.text('Mode: Edits allowed'));

    // A step goes with the words in the box, in one message, and leaves the box empty.
    expect(withCommand('/release ', '/k0-verify K4'), '/release /k0-verify K4');
    expect(withCommand('/release /k0-verify K4 ', '/k0-verify K4'), '/release /k0-verify K4', reason: 'never twice');
    await t.enterText(find.byType(TextField).first, 'Only the first page');
    await settle();
    if (!wide) await tap(find.byIcon(Icons.expand_more));
    await tap(find.text('Verify'));
    await until(find.text('Only the first page'));
    await until(find.textContaining('/k0-verify K'));
    expect(t.widget<TextField>(find.byType(TextField).first).controller!.text, '');
    await shot('11-step-with-words');

    // Every story, and a new one.
    await home();
    await tap(find.text('Stories'));
    await shot('12-stories');
    await tap(find.text('New story'));
    await shot('13-new');
    await t.enterText(find.byType(TextField), 'Vorrei che la pagina dei prezzi dicesse anche quanto costa in un anno');
    await settle();
    await tap(find.text('Continue'));
    await shot('14-new-read-back');
    final before = k0.stories.length;
    await tap(find.text('Only create'));
    await until(find.text('New story'));
    await settle(4000);
    expect(k0.stories.length, before + 1);

    await home();
    await t.drag(find.byType(ListView).first, const Offset(0, -3000));
    await settle();
    await tap(find.text('Connection to your Mac'));
    await shot('15-connection');

    // The Mac goes: how things stood stays, and nothing can be sent.
    mac.address = 'http://127.0.0.1:1';
    await k0.look();
    await tap(find.text('Close'));
    await until(find.text('Your Mac isn’t answering'));
    await shot('16-mac-away');
    await tap(find.text('Try-The-Phone'));
    await until(find.textContaining('You can read, but not write'));
    expect(find.byType(TextField), findsNothing);
    expect(find.byType(Mic), findsNothing);
    mac.address = address;
    await tap(find.text('Try again'));
    await until(find.text('Write to Claude'));
  });
}
