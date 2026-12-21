import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:record/record.dart';

import 'look.dart';
import 'model.dart';
import 'recording.dart';

/// Listens, sends the sound to the Mac while the person is still speaking, and brings back what
/// Whisper wrote there. It comes back to be read: nothing said here goes to Claude by itself.
///
/// What is said is kept on the phone first, and goes from there: a network that drops, a Mac that
/// does not answer, an app that is closed lose none of it. When the words cannot come back now they
/// come later, into the box of `target` — a session, or `new` for a new story.
Future<String?> listen(BuildContext context, K0 k0, String target) => showModalBottomSheet<String>(
  context: context,
  isDismissible: false,
  enableDrag: false,
  backgroundColor: Colors.transparent,
  constraints: const BoxConstraints(maxWidth: 640),
  builder: (_) => _Listening(k0, target),
);

/// What was said, after what was already written.
String joined(String before, String said) {
  if (said.isEmpty) return before;
  if (before.isEmpty || RegExp(r'\s$').hasMatch(before)) return '$before$said';
  return '$before $said';
}

class _Listening extends StatefulWidget {
  const _Listening(this.k0, this.target);
  final K0 k0;
  final String target;
  @override
  State<_Listening> createState() => _ListeningState();
}

enum _Now { starting, speaking, writing, kept, failed }

class _ListeningState extends State<_Listening> {
  final _recorder = AudioRecorder();
  StreamSubscription<Uint8List>? _sound;
  Recording? _r;
  Future<void> _adding = Future.value();
  Timer? _sending;
  _Now _now = _Now.starting;
  String? _why;

  /// The Mac did not take the last piece: it is kept here, and said while speaking.
  bool _away = false;

  /// Cancel pressed once on something long: the second press throws it away.
  bool _sure = false;
  int _bytes = 0;
  final _levels = List<double>.filled(17, 0, growable: true);

  Recordings get _recordings => widget.k0.recordings;

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  /// Recording begins at once, whether the Mac answers or not.
  Future<void> _start() async {
    try {
      if (!await _recorder.hasPermission()) {
        return _fail('k0 cannot use the microphone. Allow it in this device’s settings, or write instead.');
      }
      _r = _recordings.begin(widget.target);
      final stream = await _recorder.startStream(
        const RecordConfig(encoder: AudioEncoder.pcm16bits, sampleRate: rate, numChannels: 1, noiseSuppress: true),
      );
      _sound = stream.listen(_heard);
      // Every second, what is new goes; a failure is tried again the second after.
      _sending = Timer.periodic(const Duration(seconds: 1), (_) => _send());
      if (mounted) setState(() => _now = _Now.speaking);
    } on Exception catch (e) {
      _fail('$e');
    }
  }

  void _fail(String why) {
    if (!mounted) return;
    setState(() {
      _now = _Now.failed;
      _why = why;
    });
  }

  void _heard(Uint8List sound) {
    final r = _r!;
    _bytes += sound.length;
    _adding = _adding.then((_) => _recordings.add(r, sound));
    var peak = 0;
    final samples = ByteData.sublistView(sound);
    for (var i = 0; i + 1 < sound.length; i += 32) {
      peak = math.max(peak, samples.getInt16(i, Endian.little).abs());
    }
    if (mounted) {
      setState(() {
        _levels
          ..removeAt(0)
          ..add(math.sqrt(peak / 32768));
      });
    }
  }

  Future<void> _send() async {
    final r = _r;
    if (r == null || _now != _Now.speaking) return;
    try {
      await _adding;
      await _recordings.push(r);
      if (_away && mounted) setState(() => _away = false);
    } on Exception {
      if (!_away && mounted) setState(() => _away = true);
    }
  }

  Future<void> _stop() async {
    _sending?.cancel();
    await _recorder.stop();
    await _sound?.cancel();
    _sound = null;
    await _adding;
  }

  Future<void> _done() async {
    setState(() => _now = _Now.writing);
    try {
      if (_sound != null) await _stop();
      final said = await _recordings.finish(_r!);
      if (mounted) Navigator.pop(context, said);
    } on Exception {
      // Kept on the phone: it goes when the Mac answers, and its words go into the box.
      if (mounted) setState(() => _now = _Now.kept);
    }
  }

  Future<void> _cancel() async {
    // More than five seconds said: one press is not enough to lose it.
    if (!_sure && _bytes > rate * 2 * 5 && _now != _Now.kept) return setState(() => _sure = true);
    if (_sound != null) await _stop();
    final r = _r;
    if (r != null && _now != _Now.kept) await _recordings.drop(r);
    if (mounted) Navigator.pop(context);
  }

  @override
  void dispose() {
    _sending?.cancel();
    unawaited(_sound?.cancel());
    unawaited(_recorder.dispose());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    final ready = _now == _Now.speaking;
    final writing = _now == _Now.writing;
    return Material(
      color: p.background,
      borderRadius: const BorderRadius.vertical(top: Radius.circular(20)),
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 20, 16, 16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              SizedBox(
                height: 54,
                child: writing
                    ? Center(
                        child: SizedBox.square(
                          dimension: 30,
                          child: CircularProgressIndicator(color: p.foreground, strokeWidth: 3),
                        ),
                      )
                    : Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          for (final level in _levels)
                            AnimatedContainer(
                              duration: const Duration(milliseconds: 90),
                              width: 6,
                              height: 8 + 40 * level.clamp(0, 1).toDouble(),
                              margin: const EdgeInsets.symmetric(horizontal: 3),
                              decoration: BoxDecoration(color: p.foreground, borderRadius: BorderRadius.circular(3)),
                            ),
                        ],
                      ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 20),
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    switch (_now) {
                      _Now.failed => _why ?? '',
                      _Now.kept =>
                        'Saved on this phone. It is written down and put in the box as soon as your Mac answers.',
                      _Now.writing => 'Your Mac is writing it down…',
                      _Now.speaking when _away =>
                        'Speak on: your Mac isn’t answering, and this phone keeps what you say.',
                      _Now.speaking => 'Speak now.',
                      _Now.starting => 'One moment…',
                    },
                    textAlign: TextAlign.center,
                    style: TextStyle(
                      fontSize: 21,
                      height: 1.4,
                      color: _now == _Now.failed || _now == _Now.kept ? p.foreground : p.mutedForeground,
                    ),
                  ),
                ),
              ),
              Row(
                children: [
                  if (_now == _Now.kept) ...[
                    Expanded(child: Btn('Close', () => Navigator.pop(context), full: true)),
                    const SizedBox(width: 8),
                    Expanded(child: Btn('Try again', _done, kind: Kind.primary, full: true)),
                  ] else ...[
                    Expanded(
                      child: Btn(
                        _sure ? 'Throw it away' : 'Cancel',
                        writing ? null : _cancel,
                        kind: _sure ? Kind.red : Kind.plain,
                        full: true,
                      ),
                    ),
                    if (_now != _Now.failed) ...[
                      const SizedBox(width: 8),
                      Expanded(child: Btn('Done', ready ? _done : null, kind: Kind.primary, full: true)),
                    ],
                  ],
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
