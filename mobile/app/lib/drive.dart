/// The driving mode: k0 as it is in the car, on the phone and on the tablet, for whoever has no
/// CarPlay, and for trying it at a desk.
///
/// What is on the screen, what is said and what goes to the Mac are decided by the shared core
/// (`mobile/core/src/car.rs`), the same as in the car: here it is drawn. On an iPhone the driver is
/// CarPlay's own (`ios/Runner/CarDriver.swift`); on Android it is [Here].
library;

import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:record/record.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import 'core.dart';
import 'door.dart';
import 'look.dart';
import 'model.dart';
import 'net.dart';
import 'recording.dart' show rate;

typedef Json = Map<String, dynamic>;

/// Where there is a driving mode: a page can keep neither the screen on nor the voice going.
bool get canDrive => !kIsWeb;

/// Whoever speaks and listens, and says what to draw.
abstract class Driver {
  final screen = ValueNotifier<Json>(const {'kind': 'wait'});

  /// How loud it is, 0 to 1, for the wave.
  final level = ValueNotifier<double>(0);
  void start();
  void stop();
  void look();
  void tap(String action, [String x = '']);

  static Driver of(K0 k0) => defaultTargetPlatform == TargetPlatform.iOS ? _Phone() : Here(k0.mac);
}

/// On an iPhone: the voice of the car, asked for through a channel.
class _Phone extends Driver {
  static const _to = MethodChannel('k0/drive');
  StreamSubscription<Object?>? _from;

  @override
  void start() {
    _from = const EventChannel('k0/drive/screen').receiveBroadcastStream().listen((said) {
      final m = said! as Map<Object?, Object?>;
      if (m['level'] case final double l) level.value = l;
      if (m['screen'] case final Map<Object?, Object?> s) {
        screen.value = _plain(s) as Json;
      }
    });
    unawaited(_to.invokeMethod<void>('start'));
  }

  static Object? _plain(Object? v) => switch (v) {
    final Map<Object?, Object?> m => {for (final e in m.entries) '${e.key}': _plain(e.value)},
    final List<Object?> l => [for (final x in l) _plain(x)],
    _ => v,
  };

  @override
  void stop() {
    unawaited(_to.invokeMethod<void>('stop'));
    unawaited(_from?.cancel());
  }

  @override
  void look() => unawaited(_to.invokeMethod<void>('look'));
  @override
  void tap(String action, [String x = '']) => unawaited(_to.invokeMethod<void>('tap', {'action': action, 'x': x}));
}

enum _Doing { nothing, speaking, listening, writing }

/// Everywhere else: the device's own voice, its microphone, and Whisper on the Mac.
class Here extends Driver {
  Here(this.mac, {this.voice, this.sound, this.heard});
  final Mac mac;

  /// For the trials: who speaks instead of the device, and what is heard instead of its microphone.
  final Future<void> Function(String text, String lang)? voice;
  final Stream<Uint8List>? sound;
  final void Function(String text)? heard;
  final Core _core = Core();
  static const _voice = MethodChannel('k0/voice');
  final AudioRecorder _recorder = AudioRecorder();
  final Map<String, StreamSubscription<Json>> _followed = {};
  Timer? _next;
  StreamSubscription<Uint8List>? _sound;
  _Doing _doing = _Doing.nothing;
  String _stamp = '', _lang = 'en';
  bool _going = false, _mayOver = true, _over = false;

  /// Which thing is being said or heard: what is left of the one before is not listened to.
  int _turn = 0;
  Uint8List _before = Uint8List(0);
  _Take? _take;

  Json _ask(Json what) => _core.call(what);

  @override
  void start() {
    _going = true;
    _tell({'lang': PlatformDispatcher.instance.locale.languageCode});
    unawaited(_quietly('POST', '/api/drive'));
    _look();
  }

  @override
  void stop() {
    _going = false;
    _next?.cancel();
    for (final f in _followed.values) {
      unawaited(f.cancel());
    }
    _followed.clear();
    _release();
    unawaited(_quietly('DELETE', '/api/drive'));
    unawaited(_recorder.dispose());
    _core.close();
  }

  Future<void> _quietly(String method, String path, [Object? body]) async {
    try {
      await mac.ask(method, path, body: body);
    } on Exception {
      // The first screen says by itself when the Mac is away.
    }
  }

  @override
  void look() => unawaited(_look());

  Future<void> _look() async {
    _next?.cancel();
    if (!_going) return;
    try {
      final home = await mac.ask('GET', '/api/home?car=$_lang${_stamp.isEmpty ? '' : '&since=$_stamp'}');
      _stamp = home['stamp'] as String? ?? _stamp;
      _tell({'home': home});
    } on Exception {
      _stamp = '';
      _tell({'away': true});
    }
    _next?.cancel();
    if (_going) _next = Timer(const Duration(seconds: 3), _look);
  }

  @override
  void tap(String action, [String x = '']) {
    _hush();
    _tell({'tap': action, 'x': x});
  }

  /// One event to the core, and everything it says to do.
  void _tell(Json event) {
    if (!_going) return;
    final out = _ask({'do': 'car', 'car': event});
    _lang = out['lang'] as String? ?? _lang;
    _mayOver = out['over'] != false;
    final now = out['screen'] as Json;
    if (!mapEquals(now, screen.value)) screen.value = now;
    final news = event.containsKey('home') || event.containsKey('event') || event.containsKey('history');
    if (out['say'] case final String say) {
      unawaited(_speak(say));
    } else if (news) {
      // Nothing about the voice has changed.
    } else if (out['listen'] == true) {
      unawaited(_listen());
    } else if (now['mode'] == null) {
      _release();
    }
    for (final r in (out['send'] as List).cast<Json>()) {
      unawaited(_carry(r));
    }
    _follow((out['follow'] as List).cast<String>().toSet());
  }

  Future<void> _carry(Json r) async {
    Json done;
    try {
      final said = await mac.ask(
        r['method'] as String,
        r['path'] as String,
        body: r['body'],
        wait: Duration(seconds: r['wait'] as int? ?? 40),
      );
      done = {'ok': true, 'body': said};
    } on Refused catch (e) {
      done = {'ok': false, 'why': e.why};
    } on Exception {
      done = {'ok': false, 'why': _lang == 'it' ? 'il Mac non risponde.' : 'the Mac isn’t answering.'};
    }
    _tell({
      'done': {...done, 'tag': r['tag']},
    });
  }

  void _follow(Set<String> now) {
    for (final gone in _followed.keys.where((s) => !now.contains(s)).toList()) {
      unawaited(_followed.remove(gone)!.cancel());
    }
    for (final s in now.where((s) => !_followed.containsKey(s))) {
      // What arrives while the past is being read waits here, and comes after it.
      List<Json>? waiting = [];
      void hear(Json e) => _tell({
        'event': {'session': s, 'event': e},
      });
      _followed[s] = mac
          .listen(s)
          .listen(
            (e) async {
              if (e['k0'] == 'hello') {
                try {
                  final past = await mac.ask('GET', '/api/session/$s/history', wait: const Duration(seconds: 40));
                  _tell({
                    'history': {'session': s, 'lines': past['lines'], 'cwd': past['cwd']},
                  });
                } on Exception {
                  // What comes live is enough to know what it asks.
                }
                waiting?.forEach(hear);
                waiting = null;
              } else if (waiting != null) {
                waiting!.add(e);
              } else {
                hear(e);
              }
            },
            // Opened again at the next look.
            onError: (Object _) => _followed.remove(s),
            onDone: () => _followed.remove(s),
            cancelOnError: true,
          );
    }
  }

  // ── The voice ────────────────────────────────────────────────────────────

  Future<void> _speak(String text) async {
    _hush();
    final mine = _turn;
    _doing = _Doing.speaking;
    _ask({
      'do': 'ear',
      'ear': {'reset': true},
    });
    if (_mayOver) unawaited(_open());
    try {
      await (voice?.call(text, _lang) ?? _voice.invokeMethod<void>('speak', {'text': text, 'lang': _lang}));
    } on Exception catch (e) {
      unawaited(_quietly('POST', '/api/log', {'what': 'audio: the voice did not speak: $e'}));
    }
    if (mine != _turn) return;
    _doing = _Doing.nothing;
    _tell({'spoken': true});
  }

  Future<void> _listen() async {
    // Asked again while it already listens, or while what was said is being written down: it goes on.
    if (_doing == _Doing.listening || _doing == _Doing.writing) return;
    _turn++;
    _doing = _Doing.listening;
    _over = false;
    _ask({
      'do': 'ear',
      'ear': {'reset': true},
    });
    if (!await _open()) _tell({'deaf': 'mic'});
  }

  void _hush() {
    _turn++;
    _doing = _Doing.nothing;
    unawaited(_voice.invokeMethod<void>('stop'));
    _take?.drop();
    _take = null;
  }

  /// The microphone, open for as long as they talk: k0 can be spoken over.
  Future<bool> _open() async {
    if (_sound != null) return true;
    if (sound case final from?) {
      _sound = from.listen(_piece);
      return true;
    }
    try {
      if (!await _recorder.hasPermission()) return false;
      final stream = await _recorder.startStream(
        const RecordConfig(
          encoder: AudioEncoder.pcm16bits,
          sampleRate: rate,
          numChannels: 1,
          echoCancel: true,
          noiseSuppress: true,
          androidConfig: AndroidRecordConfig(audioSource: AndroidAudioSource.voiceCommunication),
        ),
      );
      if (!_going) return false;
      _sound = stream.listen(_piece);
      return true;
    } on Exception catch (e) {
      unawaited(_quietly('POST', '/api/log', {'what': 'audio: the microphone did not open: $e'}));
      return false;
    }
  }

  void _release() {
    _hush();
    level.value = 0;
    final sound = _sound;
    _sound = null;
    if (sound == null) return;
    unawaited(sound.cancel().then((_) => _recorder.stop()));
  }

  void _piece(Uint8List sound) {
    final samples = ByteData.sublistView(sound);
    final n = sound.length ~/ 2;
    if (n == 0) return;
    var sum = 0.0;
    for (var i = 0; i < n; i++) {
      final v = samples.getInt16(i * 2, Endian.little) / 32768;
      sum += v * v;
    }
    final loud = math.sqrt(sum / n);
    level.value = math.min(1, loud * 9);
    final speaking = _doing == _Doing.speaking;
    if (_doing != _Doing.listening && !(speaking && _mayOver)) return;
    final now = _ask({
      'do': 'ear',
      'ear': {'level': loud, 'ms': n * 1000 / rate, 'over': speaking},
    })['is'];
    // Three quarters of a second before it began too, or its first word is lost.
    final kept = BytesBuilder()
      ..add(_before)
      ..add(sound);
    final all = kept.takeBytes();
    _before = all.length > 24000 ? Uint8List.sublistView(all, all.length - 24000) : all;
    switch (now) {
      case 'began':
        _over = speaking;
        _take = _Take(mac, _before);
        if (speaking) {
          _turn++;
          _doing = _Doing.listening;
          unawaited(_voice.invokeMethod<void>('stop'));
          _tell({'interrupt': true});
        }
      case 'speaking':
        _take?.add(sound);
      case 'ended':
        _take?.add(sound);
        unawaited(_write());
      case 'nothing':
        _doing = _Doing.nothing;
        _tell({'heard': ''});
    }
  }

  Future<void> _write() async {
    final take = _take;
    if (take == null) return;
    _take = null;
    _doing = _Doing.writing;
    final mine = _turn;
    final said = await take.end(_lang);
    if (mine != _turn) return;
    _doing = _Doing.nothing;
    if (said == null) return _tell({'deaf': 'mac'});
    heard?.call(said.$1);
    // A noise that was no word: k0 goes on listening.
    if (said.$1.isEmpty) return unawaited(_listen());
    _tell({'heard': said.$1, 'lang': said.$2, 'over': _over});
  }
}

/// One thing being said, on its way to the Mac while it is still being spoken.
class _Take {
  _Take(this.mac, Uint8List before) {
    _sound.add(before);
    _push();
  }
  final Mac mac;
  final BytesBuilder _sound = BytesBuilder();
  int _sent = 0;
  String? _id;
  Future<void>? _going;
  bool _over = false;

  void add(Uint8List sound) {
    _sound.add(sound);
    if (_sound.length - _sent > rate) _push();
  }

  void _push() {
    if (_going != null || _over) return;
    _going = _send().whenComplete(() => _going = null).catchError((Object _) {});
  }

  Future<void> _send() async {
    _id ??= (await mac.ask('POST', '/api/voice'))['id'] as String;
    final all = _sound.toBytes();
    if (_sent >= all.length) return;
    await mac.ask('POST', '/api/voice/$_id?at=$_sent', bytes: Uint8List.sublistView(all, _sent));
    _sent = all.length;
  }

  /// What was said and its language, or `null` when the Mac could not say.
  Future<(String, String)?> end(String lang) async {
    _over = true;
    await _going;
    for (var n = 0; n < 3; n++) {
      try {
        if (_sent < _sound.length) await _send();
        final said = await mac.ask('POST', '/api/voice/$_id/end?lang=$lang', wait: const Duration(seconds: 30));
        return ((said['text'] as String? ?? '').trim(), said['lang'] as String? ?? '');
      } on Exception {
        await Future<void>.delayed(const Duration(milliseconds: 300));
      }
    }
    return null;
  }

  void drop() {
    _over = true;
    if (_id case final id?) {
      unawaited(mac.ask('DELETE', '/api/voice/$id').then((_) {}, onError: (Object _) {}));
    }
  }
}

// ── What is drawn ────────────────────────────────────────────────────────────

/// The colours of the car (`docs/mockup/style.css`, `--car-*`): flat, light or dark.
class _Car {
  const _Car(this.paper, this.cell, this.ink, this.muted, this.line, this.grey);
  final Color paper, cell, ink, muted, line, grey;
  static const light = _Car(
    Color(0xffe9e9ee),
    Color(0xffffffff),
    Color(0xff111111),
    Color(0xff63636b),
    Color(0xffd4d4db),
    Color(0xffc4c4cb),
  );
  static const dark = _Car(
    Color(0xff000000),
    Color(0xff1c1c1f),
    Color(0xfff5f5f7),
    Color(0xffa1a1aa),
    Color(0xff2d2d33),
    Color(0xff4a4a51),
  );
  static _Car of(BuildContext c) => Theme.of(c).brightness == Brightness.dark ? dark : light;
}

/// What is around the driving mode, up to the edges of the screen.
Color driveEdge(BuildContext context) => _Car.of(context).paper;

const _yes = Color(0xff2f9e5b), _on = Color(0xffd96e4a);

class DriveMode extends StatefulWidget {
  const DriveMode(this.k0, {super.key, required this.lock, this.driver});
  final K0 k0;
  final Lock lock;

  /// The tests bring their own.
  final Driver? driver;
  @override
  State<DriveMode> createState() => _DriveModeState();
}

class _DriveModeState extends State<DriveMode> with WidgetsBindingObserver {
  late Driver _d;
  Timer? _awake;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _begin();
    unawaited(WakelockPlus.enable().catchError((Object _) {}));
    // Nobody touches the screen while driving: that is no reason to ask for a face.
    _awake = Timer.periodic(const Duration(minutes: 1), (_) => widget.lock.touched());
  }

  void _begin() => _d = (widget.driver ?? Driver.of(widget.k0))..start();

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) _leave();
  }

  void _leave() => widget.k0.go(Place.home);

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _awake?.cancel();
    _d.stop();
    unawaited(WakelockPlus.toggle(enable: widget.lock.always).catchError((Object _) {}));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = _Car.of(context);
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (_, _) => _leave(),
      child: ColoredBox(
        color: c.paper,
        child: LayoutBuilder(
          builder: (context, box) {
            // Drawn for a car's 700 points across, and as big as there is room for.
            final up = box.maxHeight > box.maxWidth;
            final k = math.min(box.maxWidth / (up ? 390 : 700), box.maxHeight / (up ? 640 : 380)).clamp(.7, 1.9);
            return ValueListenableBuilder(valueListenable: _d.screen, builder: (context, s, _) => _screen(s, c, k, up));
          },
        ),
      ),
    );
  }

  void _tap(Json b) {
    unawaited(HapticFeedback.selectionClick());
    _d.tap(b['action'] as String? ?? '', b['x'] as String? ?? '');
  }

  Widget _screen(Json s, _Car c, double k, bool up) {
    TextStyle text(double size, [FontWeight w = FontWeight.w600]) =>
        TextStyle(fontSize: size * k, height: 1.2, fontWeight: w, color: c.ink);
    Widget pill(Object? b, {IconData? icon, VoidCallback? tap}) {
      if (b is! Json) return const SizedBox();
      final on = b['on'] == true, send = b['action'] == 'send', off = b['off'] == true;
      final ink = on || send ? Colors.white : c.ink;
      return Opacity(
        opacity: off ? .4 : 1,
        child: Material(
          color: on
              ? _on
              : send
              ? _yes
              : c.cell,
          shape: const StadiumBorder(),
          child: InkWell(
            customBorder: const StadiumBorder(),
            onTap: off ? null : tap ?? () => _tap(b),
            child: Container(
              constraints: BoxConstraints(minHeight: 48 * k, minWidth: 48 * k),
              padding: EdgeInsets.symmetric(horizontal: (icon != null && b['label'] == null ? 0 : 20) * k),
              alignment: Alignment.center,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (icon != null) Icon(icon, size: 21 * k, color: ink),
                  if (icon != null && b['label'] != null) SizedBox(width: 7 * k),
                  if (b['label'] case final String label) Text(label, style: text(16).copyWith(color: ink)),
                ],
              ),
            ),
          ),
        ),
      );
    }

    final kind = s['kind'], home = kind == 'home';
    final IconData? leftIcon = home ? Icons.mic_none_rounded : null,
        rightIcon = switch (s['right']) {
          {'on': true} => Icons.circle,
          {'action': 'continuous'} => Icons.circle_outlined,
          _ => null,
        };
    final leave = pill(const {'action': 'leave'}, icon: Icons.close_rounded, tap: _leave);
    if (kind == 'wait') return const Center(child: CircularProgressIndicator());
    if (kind == 'car' || kind == 'away') {
      final car = kind == 'car';
      return Center(
        child: Container(
          margin: EdgeInsets.all(20 * k),
          padding: EdgeInsets.all(28 * k),
          decoration: BoxDecoration(color: c.cell, borderRadius: BorderRadius.circular(28 * k)),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                car ? 'k0 is on your car’s screen' : '${s['title']}',
                textAlign: TextAlign.center,
                style: text(23, FontWeight.w700),
              ),
              if (!car) ...[
                SizedBox(height: 8 * k),
                Text('${s['about']}', style: text(16, FontWeight.w400).copyWith(color: c.muted)),
              ],
              SizedBox(height: 18 * k),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (!car) ...[
                    Material(
                      color: c.line,
                      shape: const StadiumBorder(),
                      child: InkWell(
                        customBorder: const StadiumBorder(),
                        onTap: _d.look,
                        child: Padding(
                          padding: EdgeInsets.symmetric(horizontal: 34 * k, vertical: 14 * k),
                          child: Text('${s['again']}', style: text(17)),
                        ),
                      ),
                    ),
                    SizedBox(width: 12 * k),
                  ],
                  leave,
                ],
              ),
            ],
          ),
        ),
      );
    }

    final title = Text(
      '${kind == 'voice' ? '' : s['title']}',
      textAlign: TextAlign.center,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
      style: text(18, FontWeight.w700),
    );
    Widget corner(Widget w) => up
        ? Flexible(
            child: FittedBox(fit: BoxFit.scaleDown, child: w),
          )
        : w;
    return Padding(
      padding: EdgeInsets.fromLTRB(14 * k, 12 * k, 14 * k, 0),
      child: Column(
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              // On its side there is room for the title between the two corners; upright it goes under.
              corner(
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (home) ...[leave, SizedBox(width: 8 * k)],
                    pill(s['left'], icon: leftIcon),
                  ],
                ),
              ),
              if (up) SizedBox(width: 8 * k) else Expanded(child: title),
              corner(pill(s['right'], icon: rightIcon)),
            ],
          ),
          if (up && kind != 'voice')
            Padding(
              padding: EdgeInsets.only(top: 14 * k),
              child: title,
            ),
          SizedBox(height: 10 * k),
          Expanded(
            child: switch (kind) {
              'list' || 'choices' => _rows(s, c, k, text),
              // Never cut: with little room it is all drawn smaller.
              'voice' => FittedBox(
                fit: BoxFit.scaleDown,
                child: SizedBox(width: 380 * k, child: _voice(s, c, k, text)),
              ),
              _ => _groups(s, c, k, up, text),
            },
          ),
        ],
      ),
    );
  }

  Widget _groups(Json s, _Car c, double k, bool up, TextStyle Function(double, [FontWeight]) text) {
    final cells = [
      for (final b in (s['cells'] as List).cast<Json>())
        Semantics(
          button: true,
          child: InkWell(
            borderRadius: BorderRadius.circular(24 * k),
            onTap: () => _tap(b),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Stack(
                  clipBehavior: Clip.none,
                  children: [
                    Container(
                      width: 112 * k,
                      height: 112 * k,
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        color: b['tint'] == 'grey' ? c.grey : Stand.of(b['tint']).colour,
                      ),
                      child: Icon(
                        switch (b['tint']) {
                          'approve' => Icons.verified_user_outlined,
                          'ask' => Icons.contact_support_outlined,
                          'turn' => Icons.flag_outlined,
                          _ => Icons.add_rounded,
                        },
                        size: 52 * k,
                        color: b['tint'] == 'grey' ? c.ink : ink,
                      ),
                    ),
                    if ((b['badge'] as int? ?? 0) > 0)
                      Positioned(
                        right: -2 * k,
                        top: -2 * k,
                        child: Container(
                          constraints: BoxConstraints(minWidth: 34 * k, minHeight: 34 * k),
                          alignment: Alignment.center,
                          decoration: ShapeDecoration(color: c.ink, shape: const StadiumBorder()),
                          child: Text('${b['badge']}', style: text(18, FontWeight.w700).copyWith(color: c.paper)),
                        ),
                      ),
                  ],
                ),
                SizedBox(height: 12 * k),
                SizedBox(
                  width: 150 * k,
                  child: Text('${b['label']}', textAlign: TextAlign.center, style: text(18)),
                ),
              ],
            ),
          ),
        ),
    ];
    Widget row(List<Widget> l) => Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: l);
    return FittedBox(
      fit: BoxFit.scaleDown,
      child: SizedBox(
        width: (up ? 360 : 660) * k,
        child: up
            ? Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  row(cells.sublist(0, 2)),
                  SizedBox(height: 34 * k),
                  row(cells.sublist(2)),
                ],
              )
            : row(cells),
      ),
    );
  }

  Widget _rows(Json s, _Car c, double k, TextStyle Function(double, [FontWeight]) text) {
    final rows = (s['rows'] as List).cast<Json>();
    if (rows.isEmpty) {
      return Center(child: Text('${s['empty']}', style: text(24, FontWeight.w700)));
    }
    return ListView.separated(
      padding: EdgeInsets.only(bottom: 16 * k),
      itemCount: rows.length,
      separatorBuilder: (_, _) => SizedBox(height: 8 * k),
      itemBuilder: (context, i) {
        final r = rows[i], on = r['on'] == true;
        return Material(
          color: c.cell,
          borderRadius: BorderRadius.circular(14 * k),
          child: InkWell(
            borderRadius: BorderRadius.circular(14 * k),
            onTap: () => _tap(r),
            child: Container(
              constraints: BoxConstraints(minHeight: 68 * k),
              padding: EdgeInsets.symmetric(horizontal: 16 * k, vertical: 10 * k),
              child: Row(
                children: [
                  if (r['tint'] case final String tint)
                    Container(
                      width: 18 * k,
                      height: 18 * k,
                      decoration: BoxDecoration(shape: BoxShape.circle, color: Stand.of(tint).colour),
                    )
                  else
                    CircleAvatar(
                      radius: 18 * k,
                      backgroundColor: on ? _yes : c.line,
                      child: on
                          ? Icon(Icons.check_rounded, size: 22 * k, color: Colors.white)
                          : r['number'] == null
                          ? Icon(Icons.mic_none_rounded, size: 20 * k, color: c.ink)
                          : Text('${r['number']}', style: text(17, FontWeight.w700)),
                    ),
                  SizedBox(width: 14 * k),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text('${r['title']}', style: text(18)),
                        if (r['detail'] case final String d)
                          Text(d, style: text(14.5, FontWeight.w400).copyWith(color: c.muted)),
                      ],
                    ),
                  ),
                  if (r['tint'] != null) Icon(Icons.chevron_right_rounded, size: 26 * k, color: c.muted),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _voice(Json s, _Car c, double k, TextStyle Function(double, [FontWeight]) text) => Column(
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        '${s['title']}',
        textAlign: TextAlign.center,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
        style: text(24, FontWeight.w700),
      ),
      SizedBox(height: 14 * k),
      Semantics(
        button: true,
        label: 'Speak',
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => _d.tap('hush'),
          child: SizedBox(width: 220 * k, height: 104 * k, child: _Wave('${s['mode']}', _d.level, c)),
        ),
      ),
      SizedBox(height: 18 * k),
      Row(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          for (final (i, b) in (s['buttons'] as List).cast<Json>().take(2).indexed) ...[
            if (i > 0) SizedBox(width: 48 * k),
            InkWell(
              borderRadius: BorderRadius.circular(20 * k),
              onTap: () => _tap(b),
              child: SizedBox(
                width: 118 * k,
                child: Column(
                  children: [
                    CircleAvatar(
                      radius: 38 * k,
                      backgroundColor: b['action'] == 'yes' ? _yes : c.cell,
                      child: Icon(
                        switch (b['action']) {
                          'yes' => Icons.check_rounded,
                          'no' => Icons.close_rounded,
                          'later' => Icons.schedule_rounded,
                          'choices' => Icons.format_list_numbered_rounded,
                          _ => Icons.stop_rounded,
                        },
                        size: 34 * k,
                        color: b['action'] == 'yes' ? Colors.white : c.ink,
                      ),
                    ),
                    SizedBox(height: 8 * k),
                    Text('${b['label']}', textAlign: TextAlign.center, style: text(16)),
                  ],
                ),
              ),
            ),
          ],
        ],
      ),
      SizedBox(height: 16 * k),
    ],
  );
}

/// The wave, with nothing around it: k0's colour while it speaks, blue while it listens and as high
/// as the voice it hears, grey and low while it thinks.
class _Wave extends StatefulWidget {
  const _Wave(this.mode, this.level, this.c);
  final String mode;
  final ValueNotifier<double> level;
  final _Car c;
  @override
  State<_Wave> createState() => _WaveState();
}

class _WaveState extends State<_Wave> with SingleTickerProviderStateMixin {
  late final AnimationController _t = AnimationController(vsync: this, duration: const Duration(milliseconds: 1100));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Still for whoever asked their device for less movement.
    MediaQuery.disableAnimationsOf(context) ? _t.value = .3 : unawaited(_t.repeat());
  }

  @override
  void dispose() {
    _t.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(painter: _Bars(widget.mode, widget.level, widget.c, _t));
}

class _Bars extends CustomPainter {
  _Bars(this.mode, this.level, this.c, this.t) : super(repaint: Listenable.merge([t, level]));
  final String mode;
  final ValueNotifier<double> level;
  final _Car c;
  final Animation<double> t;

  @override
  void paint(Canvas canvas, Size size) {
    final ink = Paint()
      ..color = switch (mode) {
        'listening' => const Color(0xff4c8df0),
        'thinking' => c.muted,
        _ => const Color(0xffec8e6d),
      };
    const n = 5;
    final w = size.height * .09, gap = w * 1.15, left = (size.width - n * w - (n - 1) * gap) / 2;
    for (var i = 0; i < n; i++) {
      final wave = math.sin(t.value * 2 * math.pi + i * 1.1).abs();
      final high = switch (mode) {
        'listening' => .22 + level.value * .7 * (.55 + wave * .45),
        'thinking' => .2 + wave * .12,
        _ => .25 + wave * .7,
      };
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromCenter(
            center: Offset(left + i * (w + gap) + w / 2, size.height / 2),
            width: w,
            height: size.height * high,
          ),
          Radius.circular(w / 2),
        ),
        ink,
      );
    }
  }

  @override
  bool shouldRepaint(_Bars old) => old.mode != mode || old.c != c;
}
