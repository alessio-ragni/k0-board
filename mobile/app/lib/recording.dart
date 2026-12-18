import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

import 'net.dart';
import 'sound_store.dart';

/// 16-bit mono at 16 kHz: what Whisper reads.
const rate = 16000;

/// One thing said into the phone, kept on it until the Mac has written it down.
class Recording {
  Recording(this.id, this.target, this.started);

  factory Recording.from(Map<String, dynamic> kept) =>
      Recording(kept['id'] as String, kept['target'] as String, kept['started'] as int)
        ..take = kept['take'] as String?
        ..sent = kept['sent'] as int? ?? 0;

  final String id;

  /// Where its words go when they come back later: a session, or `new` for a new story.
  final String target;
  final int started;

  /// The recording as the Mac knows it, and how much of it the Mac has.
  String? take;
  int sent = 0;

  /// Still being spoken.
  bool open = true;

  Map<String, dynamic> get kept => {'id': id, 'target': target, 'started': started, 'take': take, 'sent': sent};
}

/// The recordings not written down yet. They outlive the app: one interrupted is sent when it opens again.
class Recordings {
  Recordings(this.mac);
  final Mac mac;
  final SoundStore _store = SoundStore();
  final List<Recording> waiting = [];
  final Map<String, Future<void>> _pushing = {};

  Future<void> load() async {
    final kept = await mac.recallAs('voice');
    if (kept == null) return;
    waiting
      ..clear()
      // One left open when the app closed is as finished as it will ever be.
      ..addAll((jsonDecode(kept) as List).cast<Map<String, dynamic>>().map(Recording.from).map((r) => r..open = false));
  }

  Future<void> _save() => mac.keepAs('voice', jsonEncode([for (final r in waiting) r.kept]));

  Recording begin(String target) {
    final now = DateTime.now().millisecondsSinceEpoch;
    final r = Recording('$now-${math.Random().nextInt(1 << 30)}', target, now);
    waiting.add(r);
    unawaited(_save());
    return r;
  }

  Future<void> add(Recording r, Uint8List sound) => _store.add(r.id, sound);

  Future<int> length(Recording r) => _store.length(r.id);

  /// What is on the phone and not yet on the Mac, sent from where the Mac says it has got to. One at a
  /// time for each recording; a failure is thrown, and nothing is lost by it.
  Future<void> push(Recording r) {
    final going = _pushing[r.id];
    if (going != null) return going;
    // A block, not an arrow: `remove` gives back this very future, and waiting on it would be waiting
    // on oneself, for ever.
    final now = _push(r).whenComplete(() {
      _pushing.remove(r.id);
    });
    _pushing[r.id] = now;
    return now;
  }

  Future<void> _push(Recording r) async {
    for (var again = 0; again < 3; again++) {
      try {
        if (r.take == null) {
          r.take = (await mac.ask('POST', '/api/voice', body: const {}))['id'] as String;
          r.sent = 0;
          await _save();
        }
        final total = await _store.length(r.id);
        while (r.sent < total) {
          final piece = await _store.read(r.id, r.sent, 64000);
          final said = await mac.ask(
            'POST',
            '/api/voice/${r.take}?at=${r.sent}',
            bytes: piece,
            wait: const Duration(seconds: 30),
          );
          r.sent = said['have'] as int? ?? r.sent + piece.length;
        }
        await _save();
        return;
      } on Refused catch (e) {
        // The Mac lost it (k0 started again): from the beginning, from the file.
        if (e.code == 404) {
          r.take = null;
          continue;
        }
        // Something in between did not arrive: from where the Mac has got to.
        if (e.code == 409 && e.said['have'] is int) {
          r.sent = e.said['have'] as int;
          continue;
        }
        rethrow;
      }
    }
  }

  /// Sent whole, written down, and gone from the phone. Its words come back.
  Future<String> finish(Recording r) async {
    r.open = false;
    for (var again = 0; again < 2; again++) {
      await push(r);
      try {
        final said = await mac.ask(
          'POST',
          '/api/voice/${r.take}/end',
          body: const {},
          wait: const Duration(minutes: 3),
        );
        await drop(r);
        return said['text'] as String? ?? '';
      } on Refused catch (e) {
        if (e.code != 404) rethrow;
        r.take = null;
      }
    }
    throw Refused(404, 'k0 lost that recording. Say it again.');
  }

  Future<void> drop(Recording r) async {
    waiting.remove(r);
    await _store.drop(r.id);
    await _save();
    final take = r.take;
    if (take != null && r.open) mac.ask('DELETE', '/api/voice/$take').ignore();
  }
}
