import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart' show Color;

import 'look.dart';
import 'net.dart';
import 'recording.dart';
import 'session.dart';

/// A story, and the session on it when there is one, as the Mac's board has them.
class Story {
  Story(this.raw);
  final Map<String, dynamic> raw;

  String _t(String key) => raw[key] as String? ?? '';
  int get id => raw['id'] as int;
  String get key => _t('key');
  String get title => _t('title');

  /// `K12-Native-Board`.
  String get name => _t('name');
  String get repo => _t('repo');
  String get state => _t('state');
  String? get session => raw['session'] as String?;
  Stand get stand => heard ?? Stand.of(raw['stand']);

  /// The colour of its note on the Mac's board, which a session asleep keeps.
  Color get colour => (stand == Stand.off || stand == Stand.none ? Stand.of(raw['note'] ?? 'none') : stand).colour;

  /// What the session says of itself, when this device listens to it: sooner and surer than the board.
  Stand? heard;
  String get label => stand == Stand.none ? state : stand.label;
  int get since => raw['since'] as int? ?? 0;
  String get about => _t('about');
  String? get type => _some('type');
  String? get module => _some('module');
  String? _some(String key) => _t(key).isEmpty ? null : _t(key);
  bool get planned => raw['planned'] == true;

  /// Its session can be answered from here: it is in k0, not in a Terminal.
  bool get here => raw['here'] != false;
  bool get closed => const {'Done', 'Postponed', 'Discarded'}.contains(state);

  /// The repository and the branch: `k0/main`.
  String get where {
    final git = raw['git'];
    final branch = git is Map ? git['branch'] as String? : null;
    return branch == null || branch.isEmpty ? repo : '$repo/$branch';
  }

  /// What it wants, or what it is.
  String get line {
    final wants = _t('wants');
    if (stand == Stand.none) return about;
    if (stand == Stand.stopped) return 'It was closed halfway. Resume picks the work up.';
    return wants.isNotEmpty ? wants : about;
  }
}

class Repo {
  const Repo(this.name, this.path);
  final String name, path;

  // The same repository, however many times the Mac has been asked.
  @override
  bool operator ==(Object other) => other is Repo && other.path == path;
  @override
  int get hashCode => path.hashCode;
}

enum Place { home, stories, session, fresh, door, drive }

/// Everything the app knows: what the Mac says, and where the person is.
class K0 extends ChangeNotifier {
  K0(this.mac);
  final Mac mac;

  List<Story> stories = [];
  List<Repo> repos = [];

  /// `null` until it is known whether this device may come in.
  bool? paired;
  bool awake = true;

  /// k0's window is open on the Mac: without it nobody carries anything out.
  bool open = true;

  /// This Mac can write down what is said.
  bool voice = true;

  /// When the Mac last answered, for "this is how things stood".
  int heard = 0;

  Place place = Place.home;
  String? front;
  String? trouble;

  String _stamp = '';
  Timer? _next;
  bool _asking = false, _paused = false;
  final Map<String, Session> _sessions = {};

  /// What is being written to each session, and to a new story (`new`): kept on the device, so that
  /// closing the app loses none of it.
  final Map<String, String> drafts = {};

  /// Goes up when words said earlier land in a box: an open one takes them in.
  int landed = 0;

  /// Something to tell that is not a trouble.
  String? told;

  late final Recordings recordings = Recordings(mac);
  Timer? _keeping;

  /// Kept half a second after the last letter.
  void keepDrafts() {
    _keeping?.cancel();
    _keeping = Timer(const Duration(milliseconds: 500), () {
      drafts.removeWhere((_, text) => text.isEmpty);
      unawaited(mac.keepAs('drafts', jsonEncode(drafts)));
    });
  }

  /// What was said while the Mac could not hear it: sent now, and put in its box.
  bool _delivering = false;
  Future<void> _deliver() async {
    if (_delivering) return;
    _delivering = true;
    try {
      for (final r in recordings.waiting.where((r) => !r.open).toList()) {
        final said = await recordings.finish(r);
        if (said.isEmpty) continue;
        drafts[r.target] = [drafts[r.target] ?? '', said].where((t) => t.isNotEmpty).join(' ');
        landed++;
        final when = DateTime.fromMillisecondsSinceEpoch(r.started);
        told =
            'What you said at ${when.hour}:${'${when.minute}'.padLeft(2, '0')} has been written down: it is in the box.';
        keepDrafts();
        notifyListeners();
      }
    } on Exception {
      // Still away: next time.
    } finally {
      _delivering = false;
    }
  }

  static int get now => DateTime.now().millisecondsSinceEpoch;

  Iterable<Story> get live {
    for (final s in stories) {
      final said = _sessions[s.session];
      final stand = said != null && said.linked ? Stand.of(said.around['state']) : Stand.off;
      // Asleep is how the Mac saves memory: for the person it is still their turn.
      s.heard = stand == Stand.off ? null : stand;
    }
    final list = stories.where((s) => s.session != null).toList();
    final order = {for (final (n, s) in list.indexed) s.id: n};
    // In a colour, the one that has waited longest first; it does not move while nothing changes.
    list.sort((a, b) {
      final by = a.stand.index.compareTo(b.stand.index);
      if (by != 0) return by;
      final when = a.since.compareTo(b.since);
      return when != 0 ? when : order[a.id]!.compareTo(order[b.id]!);
    });
    return list;
  }

  Iterable<Story> get waiting => live.where((s) => s.stand.waits);
  Story? get story => front == null ? null : stories.where((s) => s.session == front).firstOrNull;
  Story? byKey(String key) => stories.where((s) => s.key == key).firstOrNull;
  bool get canWrite => awake && open;

  Session session(String id) => _sessions.putIfAbsent(id, () {
    final made = Session(mac, id);
    var was = '';
    // The strip and the list follow what it says, without waiting for the board.
    made.addListener(() {
      final now = '${made.linked} ${made.around['state']}';
      if (now == was) return;
      was = now;
      notifyListeners();
    });
    return made;
  });

  Future<void> start() async {
    await mac.remember();
    if (!mac.known) {
      paired = false;
      notifyListeners();
      return;
    }
    final written = await mac.recallAs('drafts');
    if (written != null) drafts.addAll((jsonDecode(written) as Map).cast<String, String>());
    await recordings.load();
    final kept = await mac.recall();
    if (kept != null) _read(jsonDecode(kept) as Map<String, dynamic>);
    await look();
  }

  /// Asks the Mac how things stand, and again in three seconds for as long as the app is in sight.
  Future<void> look() async {
    if (_asking || _paused) return;
    _asking = true;
    _next?.cancel();
    final was = (paired, awake, open, _stamp);
    try {
      if (paired != true) {
        final me = await mac.ask('GET', '/api/me');
        voice = me['voice'] == true;
      }
      final said = await mac.ask('GET', '/api/home${_stamp.isEmpty ? '' : '?since=$_stamp'}');
      paired = true;
      awake = true;
      heard = now;
      if (recordings.waiting.any((r) => !r.open)) unawaited(_deliver());
      if (said['same'] != true) {
        _read(said);
        unawaited(mac.keep(jsonEncode(said)));
      }
    } on Refused catch (e) {
      if (e.code == 401) {
        _forgotten();
      } else {
        awake = false;
      }
    } on Away {
      awake = false;
      paired ??= true;
    } finally {
      _asking = false;
    }
    if (was != (paired, awake, open, _stamp)) notifyListeners();
    if (paired == true && !_paused) _next = Timer(Duration(seconds: awake ? 3 : 8), look);
  }

  void _read(Map<String, dynamic> said) {
    _stamp = said['stamp'] as String? ?? '';
    open = said['open'] != false;
    stories = (said['stories'] as List).cast<Map<String, dynamic>>().map(Story.new).toList();
    repos = (said['repos'] as List)
        .cast<Map<String, dynamic>>()
        .map((r) => Repo(r['name'] as String, r['path'] as String))
        .toList();
    if (heard == 0) heard = said['now'] as int? ?? 0;
    // Its session is over: there is nothing left to look at.
    final alive = stories.map((s) => s.session).whereType<String>().toSet();
    for (final gone in _sessions.keys.where((id) => !alive.contains(id)).toList()) {
      _sessions.remove(gone)!.dispose();
    }
    if (front != null && !alive.contains(front)) {
      front = null;
      if (place == Place.session) place = Place.home;
    }
  }

  void _forgotten() {
    paired = false;
    place = Place.home;
    front = null;
    _stamp = '';
    stories = [];
    for (final s in _sessions.values) {
      s.dispose();
    }
    _sessions.clear();
    unawaited(mac.forget());
  }

  Future<void> pair(String address, String code) async {
    await mac.pair(
      address,
      code,
      deviceName,
      kIsWeb
          ? 'web'
          : defaultTargetPlatform == TargetPlatform.iOS
          ? 'iphone'
          : 'android',
    );
    place = Place.home;
    await look();
  }

  static String get deviceName => kIsWeb
      ? 'A browser'
      : defaultTargetPlatform == TargetPlatform.iOS
      ? 'iPhone'
      : 'Android';

  Future<void> unpair() async {
    try {
      await mac.ask('DELETE', '/api/me');
    } on Exception {
      // The Mac is away: it keeps this device on its list until somebody takes it off there.
    }
    _forgotten();
    notifyListeners();
  }

  /// The app went out of sight: nothing is listened to until it is back.
  void pause() {
    _paused = true;
    _next?.cancel();
    for (final s in _sessions.values) {
      s.dispose();
    }
    _sessions.clear();
  }

  void resume() {
    if (!_paused) return;
    _paused = false;
    notifyListeners();
    unawaited(look());
  }

  void go(Place to, [String? session]) {
    place = to;
    trouble = null;
    if (session != null) front = session;
    notifyListeners();
  }

  /// Something asked of the Mac. What it says no to is shown, in its own words.
  Future<bool> tried(Future<void> Function() what) async {
    trouble = null;
    var done = false;
    try {
      await what();
      done = true;
    } on Away {
      awake = false;
    } on Exception catch (e) {
      trouble = '$e';
    }
    notifyListeners();
    unawaited(look());
    return done;
  }

  void dismiss() {
    trouble = null;
    told = null;
    notifyListeners();
  }
}
