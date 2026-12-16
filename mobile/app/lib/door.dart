import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:local_auth/local_auth.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import 'look.dart';
import 'model.dart';

/// `k0://pair?address=https://…&code=K0-7Q4-XM2`, as the square on the Mac says it.
(String, String)? readSquare(String text) {
  final at = Uri.tryParse(text);
  if (at == null || at.scheme != 'k0' || at.host != 'pair') return null;
  final address = at.queryParameters['address'] ?? '', code = at.queryParameters['code'] ?? '';
  return address.isEmpty || code.isEmpty ? null : (address, code);
}

const _big = TextStyle(fontSize: 23, height: 1.25, fontWeight: FontWeight.w700);

/// Not connected yet: the square is read once, or the code is written.
class Pairing extends StatefulWidget {
  const Pairing(this.k0, {super.key});
  final K0 k0;
  @override
  State<Pairing> createState() => _PairingState();
}

class _PairingState extends State<Pairing> {
  final _address = TextEditingController(), _code = TextEditingController();
  bool _busy = false, _byHand = kIsWeb;

  @override
  void dispose() {
    _address.dispose();
    _code.dispose();
    super.dispose();
  }

  Future<void> _connect(String address, String code) async {
    if (_busy) return;
    setState(() => _busy = true);
    var where = address.trim().replaceAll(RegExp(r'/+$'), '');
    if (!kIsWeb && !where.contains('://')) where = 'https://$where';
    final done = await widget.k0.tried(() => widget.k0.pair(where, code));
    if (!done && !widget.k0.awake) widget.k0.trouble = 'Your Mac isn’t answering. Is Tailscale on, here and there?';
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context), trouble = widget.k0.trouble;
    Widget step(String n, String text) => Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('$n  '),
          Expanded(child: Text(text)),
        ],
      ),
    );
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 520),
        child: ListView(
          padding: const EdgeInsets.all(18),
          shrinkWrap: true,
          children: [
            const Text('Connect to your Mac', style: _big),
            const SizedBox(height: 14),
            step('1.', 'On the Mac, open k0 and go to Settings → k0 Mobile.'),
            step(
              '2.',
              _byHand
                  ? 'Turn it on, press Connect a device, and write here the code it shows.'
                  : 'Turn it on, press Connect a device, and point this device at the square.',
            ),
            const SizedBox(height: 6),
            if (_byHand) ...[
              if (!kIsWeb) ...[
                TextField(
                  controller: _address,
                  autocorrect: false,
                  keyboardType: TextInputType.url,
                  decoration: const InputDecoration(labelText: 'Address', hintText: 'your-mac.tailnet.ts.net'),
                ),
                const SizedBox(height: 12),
              ],
              TextField(
                controller: _code,
                autocorrect: false,
                textCapitalization: TextCapitalization.characters,
                onSubmitted: (_) => _connect(_address.text, _code.text),
                style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600),
                decoration: const InputDecoration(labelText: 'Code', hintText: 'K0-7Q4-XM2'),
              ),
              const SizedBox(height: 14),
              Btn('Connect', _busy ? null : () => _connect(_address.text, _code.text), kind: Kind.primary, full: true),
            ] else
              Center(
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(20),
                  child: SizedBox.square(
                    dimension: 250,
                    child: MobileScanner(
                      onDetect: (seen) {
                        for (final code in seen.barcodes) {
                          final read = readSquare(code.rawValue ?? '');
                          if (read != null) unawaited(_connect(read.$1, read.$2));
                        }
                      },
                      errorBuilder: (context, _) => ColoredBox(
                        color: p.muted,
                        child: const Center(
                          child: Padding(
                            padding: EdgeInsets.all(20),
                            child: Text('The camera cannot be used here. Write the code instead.'),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            if (trouble != null)
              Padding(
                padding: const EdgeInsets.only(top: 14),
                child: Text(trouble, style: TextStyle(color: p.danger)),
              ),
            const SizedBox(height: 14),
            if (!kIsWeb)
              Quiet(
                _byHand ? 'Read the square instead' : 'Write the code instead',
                () => setState(() => _byHand = !_byHand),
              ),
            Text(
              'The Mac and this device have to be on the same Tailscale network. Nothing goes through k0 Cloud.',
              style: quiet(context),
            ),
          ],
        ),
      ),
    );
  }
}

/// Connected: how it stands, the screen that stays on, and the way out.
class Connection extends StatelessWidget {
  const Connection(this.k0, this.lock, {super.key});
  final K0 k0;
  final Lock lock;

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    Widget choice(String label, bool on) => Expanded(
      child: Semantics(
        button: true,
        selected: lock.always == on,
        child: Material(
          color: lock.always == on ? p.foreground : p.button,
          borderRadius: BorderRadius.circular(999),
          child: InkWell(
            borderRadius: BorderRadius.circular(999),
            onTap: () => lock.keepOn(on),
            child: SizedBox(
              height: 44,
              child: Center(
                child: Text(
                  label,
                  style: TextStyle(fontWeight: FontWeight.w600, color: lock.always == on ? p.background : p.foreground),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    return ListenableBuilder(
      listenable: lock,
      builder: (context, _) => ListView(
        padding: const EdgeInsets.all(18),
        children: [
          Text(k0.awake ? 'Connected to your Mac' : 'Your Mac isn’t answering', style: _big),
          const SizedBox(height: 14),
          Text(
            k0.awake
                ? 'Through Tailscale. Only devices you connected from the Mac can come in.'
                : 'It may be asleep, switched off or offline. k0 can’t wake it from here.',
          ),
          const SizedBox(height: 10),
          const Text('Before you go out, leave the Mac in Away, with k0 open.'),
          if (!k0.awake) ...[const SizedBox(height: 14), Btn('Try again', k0.look, kind: Kind.primary, full: true)],
          const SizedBox(height: 20),
          const Text('Keep the screen on', style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
          const SizedBox(height: 4),
          Text(
            kIsWeb ? 'For as long as this page is in sight.' : 'For as long as k0 is open here. It does not ask for your face or your finger again until you leave it.',
            style: quiet(context),
          ),
          const SizedBox(height: 8),
          Row(children: [choice('On', true), const SizedBox(width: 8), choice('Off', false)]),
          const SizedBox(height: 24),
          Btn('Disconnect this device', k0.unpair, kind: Kind.red, full: true),
          const SizedBox(height: 8),
          Btn('Close', () => k0.go(Place.home), full: true),
        ],
      ),
    );
  }
}

/// The face or the finger: asked when the app opens and after five minutes it was not touched. With
/// the screen kept on it is not asked again while the app stays in sight. A browser has none.
class Lock extends ChangeNotifier {
  Lock(this.k0);
  final K0 k0;
  final _auth = LocalAuthentication();

  static const quietFor = Duration(minutes: 5);

  bool always = false;
  bool locked = !kIsWeb;
  String? why;
  bool _asking = false;
  DateTime _touched = DateTime.now();
  DateTime? _left;
  Timer? _watch;

  Future<void> start() async {
    always = await k0.mac.flag('screen');
    unawaited(WakelockPlus.toggle(enable: always).catchError((Object _) {}));
    notifyListeners();
    if (kIsWeb) return;
    _watch = Timer.periodic(const Duration(seconds: 10), (_) {
      if (!locked && !always && DateTime.now().difference(_touched) >= quietFor) close();
    });
    await ask();
  }

  void touched() => _touched = DateTime.now();

  void close() {
    if (kIsWeb) return;
    locked = true;
    notifyListeners();
  }

  /// Out of sight, the app is left: with the screen kept on too, coming back to it later asks again.
  void left() => _left ??= DateTime.now();

  void back() {
    final left = _left;
    _left = null;
    if (kIsWeb || _asking) return;
    if (left != null && DateTime.now().difference(left) >= (always ? const Duration(seconds: 30) : quietFor)) close();
    if (locked) unawaited(ask());
  }

  Future<void> ask() async {
    if (_asking || kIsWeb) return;
    _asking = true;
    why = null;
    try {
      // A device with no face, no finger and no code has nothing to ask: it is as open as it was left.
      final can = await _auth.isDeviceSupported();
      if (!can || await _auth.authenticate(localizedReason: 'Open k0, where your sessions can be answered')) {
        locked = false;
        touched();
      }
    } on Exception {
      why = 'This device did not recognise you.';
    } finally {
      _asking = false;
      notifyListeners();
    }
  }

  Future<void> keepOn(bool on) async {
    always = on;
    touched();
    notifyListeners();
    await k0.mac.setFlag('screen', on);
    await WakelockPlus.toggle(enable: on);
  }

  @override
  void dispose() {
    _watch?.cancel();
    super.dispose();
  }
}

class Locked extends StatelessWidget {
  const Locked(this.lock, {super.key});
  final Lock lock;
  @override
  Widget build(BuildContext context) => Center(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        const Text('k0', style: TextStyle(fontSize: 40, fontWeight: FontWeight.w800)),
        const SizedBox(height: 20),
        if (lock.why != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 14),
            child: Text(lock.why!, style: quiet(context, 16)),
          ),
        Btn('Unlock', lock.ask, kind: Kind.primary),
      ],
    ),
  );
}
