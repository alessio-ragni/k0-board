/// k0's colours and shapes away from the Mac, as `docs/mockup` draws them. `scripts/mockup/check.mjs`
/// holds the states, the modes and the paper here against the mockup's own.
library;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

/// Where a session stands: what it is called and its colour.
enum Stand {
  stopped('Stopped', Color(0xfff47c7c)),
  ask('Needs answer', Color(0xfffbb4b4)),
  approve('Needs approval', Color(0xfffdd0a2)),
  turn('Your turn', Color(0xfffde68a)),
  work('Working', Color(0xffa9c9f5)),
  planning('Planning', Color(0xffc9dbfb)),
  off('Asleep', Color(0xffe2dfd6)),
  none('Backlog', Color(0xffe2dfd6));

  const Stand(this.label, this.colour);
  final String label;
  final Color colour;

  static Stand of(Object? name) => Stand.values.where((s) => s.name == name).firstOrNull ?? Stand.off;

  bool get waits => index <= Stand.turn.index;
}

/// The colour of each mode, by Claude Code's word for it. Asking each time is the plain one.
const modeColours = <String, Color>{
  'plan': Color(0xff2a9d8f),
  'acceptEdits': Color(0xff8b5cf6),
  'bypassPermissions': Color(0xffdc2626),
};

/// The ink on a state's colour: those are light in both themes.
const ink = Color(0xff1f2328);

/// The paper, light or dark.
@immutable
class Paper extends ThemeExtension<Paper> {
  const Paper({
    required this.background,
    required this.foreground,
    required this.muted,
    required this.mutedForeground,
    required this.border,
    required this.accent,
    required this.titleBar,
    required this.note,
    required this.noteEdge,
    required this.button,
    required this.buttonEdge,
    required this.primary,
    required this.onPrimary,
    required this.danger,
    required this.dangerBackground,
    required this.line,
  });

  final Color background, foreground, muted, mutedForeground, border, accent, titleBar, note, noteEdge;
  final Color button, buttonEdge, primary, onPrimary, danger, dangerBackground, line;

  static const light = Paper(
    background: Color(0xfffffdf7),
    foreground: Color(0xff2b2b2b),
    muted: Color(0xfff3f1ea),
    mutedForeground: Color(0xff7d7869),
    border: Color(0xffddd8cb),
    accent: Color(0xffefece2),
    titleBar: Color(0xfff1eee5),
    note: Color(0xfffdf0b4),
    noteEdge: Color(0xffe0b300),
    button: Color(0xffdedcd4),
    buttonEdge: Color(0xffc9c5b8),
    primary: Color(0xff171717),
    onPrimary: Color(0xfffffdf7),
    danger: Color(0xffdc2626),
    dangerBackground: Color(0xfffbd9d6),
    line: Color(0xffb9b3a3),
  );

  static const dark = Paper(
    background: Color(0xff161b26),
    foreground: Color(0xffd6dbe5),
    muted: Color(0xff1f2533),
    mutedForeground: Color(0xff8c96aa),
    border: Color(0xff2c3445),
    accent: Color(0xff262e3e),
    titleBar: Color(0xff11151e),
    note: Color(0xff4a4220),
    noteEdge: Color(0xffe8c547),
    button: Color(0xff323c50),
    buttonEdge: Color(0xff435069),
    primary: Color(0xffd6dbe5),
    onPrimary: Color(0xff161b26),
    danger: Color(0xfff08a8a),
    dangerBackground: Color(0xff43252b),
    line: Color(0xff56617a),
  );

  static Paper of(BuildContext context) => Theme.of(context).extension<Paper>()!;

  @override
  Paper copyWith() => this;
  @override
  Paper lerp(Paper? other, double t) => t < .5 ? this : other ?? this;
}

/// On a phone the letters are the phone's own. A page has to bring its own with it.
const String? sans = kIsWeb ? 'Inter' : null;
String get mono => kIsWeb
    ? 'JetBrainsMono'
    : defaultTargetPlatform == TargetPlatform.iOS
    ? 'Menlo'
    : 'monospace';
const List<String> fallback = kIsWeb ? ['NotoEmoji'] : [];

ThemeData theme(Brightness brightness) {
  final p = brightness == Brightness.dark ? Paper.dark : Paper.light;
  final text = TextStyle(fontSize: 16, height: 1.45, color: p.foreground, letterSpacing: 0);
  OutlineInputBorder edge(Color c) => OutlineInputBorder(
    borderRadius: BorderRadius.circular(8),
    borderSide: BorderSide(color: c),
  );
  return ThemeData(
    brightness: brightness,
    fontFamily: sans,
    fontFamilyFallback: fallback,
    scaffoldBackgroundColor: p.background,
    canvasColor: p.background,
    colorScheme: ColorScheme.fromSeed(
      seedColor: p.primary,
      brightness: brightness,
    ).copyWith(surface: p.background, onSurface: p.foreground, primary: p.primary, onPrimary: p.onPrimary),
    textTheme: TextTheme(bodyMedium: text, bodyLarge: text),
    splashFactory: NoSplash.splashFactory,
    highlightColor: Colors.transparent,
    inputDecorationTheme: InputDecorationTheme(
      isDense: true,
      filled: true,
      fillColor: p.background,
      hintStyle: TextStyle(color: p.mutedForeground),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 13),
      border: edge(p.border),
      enabledBorder: edge(p.border),
      focusedBorder: edge(p.foreground),
    ),
    extensions: [p],
  );
}

enum Kind { plain, primary, red }

/// A button is always filled: black for what goes on, grey for the rest. White with an outline is
/// for what is picked or written in. A finger has 44 points.
class Btn extends StatelessWidget {
  const Btn(
    this.label,
    this.onTap, {
    super.key,
    this.kind = Kind.plain,
    this.full = false,
    this.fill,
    this.front,
    this.icon,
    this.tight = false,
    this.shape,
  });

  final String label;
  final VoidCallback? onTap;
  final Kind kind;
  final bool full, tight;
  final Color? fill, front;
  final IconData? icon;
  final BorderRadius? shape;

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    final (back, words, edge) = fill != null
        ? (fill!, front ?? Colors.white, fill!)
        : switch (kind) {
            Kind.plain => (p.button, p.foreground, p.buttonEdge),
            Kind.primary => (p.primary, p.onPrimary, p.primary),
            Kind.red => (p.dangerBackground, p.danger, p.dangerBackground),
          };
    final body = Row(
      mainAxisSize: full ? MainAxisSize.max : MainAxisSize.min,
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (label.isNotEmpty)
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: words, fontWeight: FontWeight.w600, fontSize: tight ? 14 : 16),
            ),
          ),
        if (icon != null) Icon(icon, color: words, size: 20),
      ],
    );
    return Semantics(
      button: true,
      enabled: onTap != null,
      child: Opacity(
        opacity: onTap == null ? .45 : 1,
        child: Material(
          color: back,
          shape: RoundedRectangleBorder(
            borderRadius: shape ?? BorderRadius.circular(9),
            side: BorderSide(color: edge),
          ),
          child: InkWell(
            onTap: onTap,
            customBorder: RoundedRectangleBorder(borderRadius: shape ?? BorderRadius.circular(9)),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 44),
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: label.isEmpty
                      ? 8
                      : tight
                      ? 10
                      : 16,
                ),
                child: body,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Words that are pressed: for what is beside the point.
class Quiet extends StatelessWidget {
  const Quiet(this.label, this.onTap, {super.key});
  final String label;
  final VoidCallback? onTap;
  @override
  Widget build(BuildContext context) => InkWell(
    onTap: onTap,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 44),
      child: Center(
        widthFactor: 1,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Text(
            label,
            style: TextStyle(
              fontSize: 14.5,
              fontWeight: FontWeight.w600,
              decoration: TextDecoration.underline,
              decorationColor: Paper.of(context).line,
            ),
          ),
        ),
      ),
    ),
  );
}

/// The microphone: black and round, or grey beside a smaller box.
class Mic extends StatelessWidget {
  const Mic(this.onTap, {super.key, this.size = 56, this.plain = false, this.label = 'Speak instead of writing'});
  final VoidCallback? onTap;
  final double size;
  final bool plain;
  final String label;
  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    return Semantics(
      button: true,
      label: label,
      child: Opacity(
        opacity: onTap == null ? .45 : 1,
        child: Material(
          color: plain ? p.button : p.primary,
          shape: CircleBorder(side: BorderSide(color: plain ? p.buttonEdge : p.primary)),
          child: InkWell(
            customBorder: const CircleBorder(),
            onTap: onTap,
            child: SizedBox.square(
              dimension: size,
              child: Icon(Icons.mic_none_rounded, size: size * .45, color: plain ? p.foreground : p.onPrimary),
            ),
          ),
        ),
      ),
    );
  }
}

TextStyle quiet(BuildContext context, [double size = 14.5]) =>
    TextStyle(color: Paper.of(context).mutedForeground, fontSize: size);

/// "9 min", "3 h", "2 d": as the notes of the board say it.
String ago(int since, int now) {
  final m = ((now - since) / 60000).floor();
  return m < 1
      ? 'now'
      : m < 60
      ? '$m min'
      : m < 1440
      ? '${m ~/ 60} h'
      : '${m ~/ 1440} d';
}

/// "42s", "9m 12s", "1h 04m": how long Claude has been at it, as the window says it.
String clock(int since, int now) {
  final n = ((now - since) / 1000).floor().clamp(0, 1 << 31);
  String two(int v) => '$v'.padLeft(2, '0');
  return n < 60
      ? '${n}s'
      : n < 3600
      ? '${n ~/ 60}m ${two(n % 60)}s'
      : '${n ~/ 3600}h ${two(n % 3600 ~/ 60)}m';
}

/// The icon of a story's type, as on the board's notes; a type a project added has the tag.
IconData iconOf(String type) => switch (type) {
  'Bug' => Icons.bug_report_outlined,
  'Feature' => Icons.auto_awesome_outlined,
  'Change' => Icons.swap_horiz_rounded,
  'Question' => Icons.help_outline_rounded,
  'Chore' => Icons.build_outlined,
  _ => Icons.sell_outlined,
};
