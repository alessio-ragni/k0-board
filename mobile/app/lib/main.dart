import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'door.dart';
import 'drive.dart';
import 'home.dart';
import 'look.dart';
import 'model.dart';
import 'net.dart';
import 'talk.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await loadCore();
  runApp(App(K0(Mac())));
}

/// Phone, tablet and browser: one interface. Narrow it is the phone's, with the strip on top; from
/// here up the list stays on the left.
const roomForTwo = 900.0;

class App extends StatefulWidget {
  const App(this.k0, {super.key, this.locked = true});
  final K0 k0;

  /// The tests have no face to show.
  final bool locked;
  @override
  State<App> createState() => _AppState();
}

class _AppState extends State<App> with WidgetsBindingObserver {
  late final Lock lock = Lock(k0);
  K0 get k0 => widget.k0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    if (widget.locked) {
      unawaited(lock.start());
    } else {
      lock.locked = false;
    }
    unawaited(k0.start());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.resumed:
        if (widget.locked) lock.back();
        k0.resume();
      case AppLifecycleState.paused || AppLifecycleState.hidden:
        lock.left();
        k0.pause();
      default:
        break;
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    lock.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'k0',
    debugShowCheckedModeBanner: false,
    theme: theme(Brightness.light),
    darkTheme: theme(Brightness.dark),
    home: ListenableBuilder(
      listenable: Listenable.merge([k0, lock]),
      builder: (context, _) {
        final p = Paper.of(context), driving = k0.place == Place.drive && k0.paired == true && !lock.locked;
        return Listener(
          onPointerDown: (_) => lock.touched(),
          child: Scaffold(
            backgroundColor: driving ? driveEdge(context) : p.titleBar,
            // Over the screen's top edge the bar's colour, under its bottom the paper.
            body: SafeArea(
              bottom: false,
              child: ColoredBox(
                color: driving ? driveEdge(context) : p.background,
                child: SafeArea(
                  top: false,
                  child: lock.locked
                      ? Locked(lock)
                      : switch (k0.paired) {
                          null => const Center(child: CircularProgressIndicator()),
                          false => Pairing(k0),
                          true when k0.place == Place.drive => DriveMode(k0, lock: lock),
                          true => LayoutBuilder(
                            builder: (context, box) => box.maxWidth >= roomForTwo ? _wide(p) : _narrow(),
                          ),
                        },
                ),
              ),
            ),
          ),
        );
      },
    ),
  );

  Widget _talk(Story s, {required bool wide}) => TalkView(
    k0,
    s,
    k0.session(s.session!),
    key: ValueKey('${s.session}-${identityHashCode(k0.session(s.session!))}'),
    wide: wide,
  );

  Widget _narrow() {
    if (k0.place == Place.door) return Connection(k0, lock);
    final story = k0.place == Place.session ? k0.story : null;
    return Column(
      children: [
        Strip(k0),
        Expanded(
          child: k0.place == Place.fresh
              ? Fresh(k0)
              : story != null
              ? _talk(story, wide: false)
              : Home(k0, wide: false),
        ),
      ],
    );
  }

  Widget _wide(Paper p) {
    final story = k0.story ?? k0.live.firstOrNull;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          width: 350,
          decoration: BoxDecoration(
            border: Border(right: BorderSide(color: p.border)),
          ),
          child: Home(k0, wide: true),
        ),
        Expanded(
          child: switch (k0.place) {
            Place.door => Connection(k0, lock),
            Place.fresh => Fresh(k0),
            _ when story != null => _talk(story, wide: true),
            _ => Center(child: Text('No session is open. Start one from Stories.', style: quiet(context, 16))),
          },
        ),
      ],
    );
  }
}
