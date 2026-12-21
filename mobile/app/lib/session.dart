import 'dart:async';

import 'package:flutter/foundation.dart';

import 'core.dart';
import 'net.dart';

/// One session as this device sees it: the past read once, then every event as it comes.
class Session extends ChangeNotifier {
  Session(this.mac, this.id) {
    unawaited(_follow());
  }

  final Mac mac;
  final String id;
  final Core _core = Core();

  List<Map<String, dynamic>> items = [];
  Map<String, dynamic> around = {};

  /// The Mac is there and what is shown is what is happening.
  bool linked = false;
  bool cut = false;
  bool _over = false;
  StreamSubscription<Map<String, dynamic>>? _heard;

  Future<void> _follow() async {
    while (!_over) {
      final done = Completer<void>();
      // What arrives while the past is being read waits here, and comes after it.
      List<Map<String, dynamic>>? waiting = [];
      _heard = mac
          .listen(id)
          .listen(
            (event) async {
              if (event['k0'] == 'hello') {
                try {
                  final past = await mac.ask('GET', '/api/session/$id/history', wait: const Duration(seconds: 40));
                  if (_over) return;
                  cut = past['cut'] == true;
                  _all(_core.call({'do': 'history', 'lines': past['lines'], 'cwd': past['cwd'], 'recent': past['recent']}));
                  for (final late in waiting ?? const <Map<String, dynamic>>[]) {
                    _hear(late);
                  }
                  waiting = null;
                  linked = true;
                  notifyListeners();
                } on Exception {
                  if (!done.isCompleted) done.complete();
                }
              } else if (waiting != null) {
                waiting!.add(event);
              } else {
                _hear(event);
                notifyListeners();
              }
            },
            onError: (Object _) {
              if (!done.isCompleted) done.complete();
            },
            onDone: () {
              if (!done.isCompleted) done.complete();
            },
          );
      await done.future;
      await _heard?.cancel();
      if (_over) return;
      if (linked) {
        linked = false;
        notifyListeners();
      }
      await Future<void>.delayed(const Duration(seconds: 3));
    }
  }

  void _all(Map<String, dynamic> said) {
    items = (said['items'] as List).cast<Map<String, dynamic>>().toList();
    around = said['around'] as Map<String, dynamic>;
  }

  void _hear(Map<String, dynamic> event) {
    final said = _core.call({'do': 'event', 'event': event});
    for (final change in (said['changes'] as List? ?? const []).cast<Map<String, dynamic>>()) {
      final at = change['at'] as int;
      final more = change['more'] as String?;
      if (more != null) {
        items[at] = {...items[at], 'text': '${items[at]['text']}$more'};
      } else {
        final item = change['item'] as Map<String, dynamic>;
        if (at < items.length) {
          items[at] = item;
        } else {
          items.add(item);
        }
      }
    }
    if (said['around'] != null) around = said['around'] as Map<String, dynamic>;
  }

  /// Done on the Mac, on the session's own tab. What it changes comes back as an event.
  Future<void> send(Map<String, dynamic> op) =>
      mac.ask('POST', '/api/session/$id/send', body: {'op': op}, wait: const Duration(seconds: 40));

  Map<String, dynamic> core(Map<String, dynamic> ask) => _core.call(ask);

  @override
  void dispose() {
    _over = true;
    unawaited(_heard?.cancel());
    _core.close();
    super.dispose();
  }
}
