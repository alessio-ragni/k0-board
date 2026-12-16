import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:record/record.dart';

import 'look.dart';
import 'model.dart';

/// Listens, sends the sound to the Mac while the person is still speaking, and brings back what
/// Whisper wrote there. It comes back to be read: nothing said here goes to Claude by itself.
Future<String?> listen(BuildContext context, K0 k0) => showModalBottomSheet<String>(
  context: context,
  isDismissible: false,
  enableDrag: false,
  backgroundColor: Colors.transparent,
  constraints: const BoxConstraints(maxWidth: 640),
  builder: (_) => _Listening(k0),
);

/// What was said, after what was already written.
String joined(String before, String said) {
  if (said.isEmpty) return before;
  if (before.isEmpty || RegExp(r'\s$').hasMatch(before)) return '$before$said';
  return '$before $said';
}

class _Listening extends StatefulWidget {
  const _Listening(this.k0);
  final K0 k0;
  @override
  State<_Listening> createState() => _ListeningState();
}

class _ListeningState extends State<_Listening> {
  final _recorder = AudioRecorder();
  StreamSubscription<Uint8List>? _sound;
  final _kept = BytesBuilder();
  Future<void> _sending = Future.value();
  String? _take, _trouble;
  bool _writing = false, _over = false;
  final _levels = List<double>.filled(17, 0, growable: true);

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  Future<void> _start() async {
    try {
      if (!await _recorder.hasPermission()) {
        return _fail('k0 cannot use the microphone. Allow it in this device’s settings, or write instead.');
      }
      final take = await widget.k0.mac.ask('POST', '/api/voice', body: const {});
      if (_over) return;
      _take = take['id'] as String;
      final stream = await _recorder.startStream(
        RecordConfig(
          encoder: AudioEncoder.pcm16bits,
          sampleRate: take['rate'] as int,
          numChannels: 1,
          noiseSuppress: true,
        ),
      );
      _sound = stream.listen(_heard);
      if (mounted) setState(() {});
    } on Exception catch (e) {
      _fail('$e');
    }
  }

  void _fail(String why) {
    if (mounted) setState(() => _trouble = why);
  }

  void _heard(Uint8List sound) {
    _kept.add(sound);
    // Half a second at a time: 16 thousand samples a second, two bytes each.
    if (_kept.length >= 16000) _send();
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

  /// One after the other, in order: a recording in pieces is a recording only in order.
  void _send() {
    final piece = _kept.takeBytes();
    if (piece.isEmpty) return;
    _sending = _sending.then((_) => widget.k0.mac.ask('POST', '/api/voice/$_take', bytes: piece));
    _sending.ignore();
  }

  Future<void> _done() async {
    setState(() => _writing = true);
    try {
      await _recorder.stop();
      await _sound?.cancel();
      _send();
      await _sending;
      final said = await widget.k0.mac.ask(
        'POST',
        '/api/voice/$_take/end',
        body: const {},
        wait: const Duration(minutes: 3),
      );
      _take = null;
      if (mounted) Navigator.pop(context, said['text'] as String? ?? '');
    } on Exception catch (e) {
      _writing = false;
      _fail('$e');
    }
  }

  @override
  void dispose() {
    _over = true;
    unawaited(_sound?.cancel());
    unawaited(_recorder.dispose());
    final take = _take;
    if (take != null) widget.k0.mac.ask('DELETE', '/api/voice/$take').ignore();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    final ready = _sound != null && !_writing && _trouble == null;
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
                child: _writing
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
                    _trouble ??
                        (_writing
                            ? 'Your Mac is writing it down…'
                            : ready
                            ? 'Speak now.'
                            : 'One moment…'),
                    textAlign: TextAlign.center,
                    style: TextStyle(
                      fontSize: 21,
                      height: 1.4,
                      color: _trouble == null ? p.mutedForeground : p.foreground,
                    ),
                  ),
                ),
              ),
              Row(
                children: [
                  Expanded(child: Btn('Cancel', () => Navigator.pop(context), full: true)),
                  if (_trouble == null) ...[
                    const SizedBox(width: 8),
                    Expanded(child: Btn('Done', ready ? _done : null, kind: Kind.primary, full: true)),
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
