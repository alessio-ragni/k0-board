/// Claude's text: titles, lists whose lines can be answered, tables, code with its Copy, and links —
/// a story by its name, a command, an address.
library;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:markdown/markdown.dart' as md;
import 'package:material_ui/material_ui.dart';

import 'look.dart';
import 'model.dart';

/// What a press on something in the text does.
class Pressed {
  const Pressed({this.story, this.command, this.address, this.line, this.named});
  final void Function(Story)? story;
  final void Function(String)? command;
  final void Function(String)? address;

  /// A line of a list, with its number when it has one.
  final void Function(String text, String? number)? line;
  final Story? Function(String key)? named;
}

class ClaudeText extends StatefulWidget {
  const ClaudeText(this.text, {super.key, this.pressed = const Pressed()});
  final String text;
  final Pressed pressed;
  @override
  State<ClaudeText> createState() => _ClaudeTextState();
}

class _ClaudeTextState extends State<ClaudeText> {
  final List<TapGestureRecognizer> _taps = [];
  String? _read;
  List<md.Node> _nodes = const [];

  void _drop() {
    for (final t in _taps) {
      t.dispose();
    }
    _taps.clear();
  }

  @override
  void dispose() {
    _drop();
    super.dispose();
  }

  TapGestureRecognizer _tap(VoidCallback what) {
    final t = TapGestureRecognizer()..onTap = what;
    _taps.add(t);
    return t;
  }

  @override
  Widget build(BuildContext context) {
    if (_read != widget.text) {
      _read = widget.text;
      _nodes = md.Document(extensionSet: md.ExtensionSet.gitHubFlavored, encodeHtml: false).parse(widget.text);
    }
    _drop();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: _blocks(_nodes));
  }

  List<Widget> _blocks(List<md.Node> nodes) {
    final out = <Widget>[];
    var loose = <md.Node>[];
    void flush() {
      if (loose.isEmpty) return;
      final line = loose;
      loose = [];
      if (line.every((n) => n.textContent.trim().isEmpty)) return;
      out.add(_words(line));
    }

    for (final node in nodes) {
      if (node is md.Element && _isBlock(node.tag)) {
        flush();
        out.add(_block(node));
      } else {
        loose.add(node);
      }
    }
    flush();
    return [
      for (final (n, w) in out.indexed)
        Padding(
          padding: EdgeInsets.only(top: n == 0 ? 0 : 9),
          child: w,
        ),
    ];
  }

  static bool _isBlock(String tag) =>
      const {'p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'pre', 'blockquote', 'table', 'hr'}.contains(tag);

  Widget _block(md.Element e) {
    final p = Paper.of(context);
    final kids = e.children ?? const <md.Node>[];
    switch (e.tag) {
      case 'h1' || 'h2' || 'h3' || 'h4' || 'h5' || 'h6':
        final size = switch (e.tag) {
          'h1' => 21.0,
          'h2' => 19.0,
          'h3' => 17.0,
          _ => 16.0,
        };
        return _words(kids, TextStyle(fontSize: size, fontWeight: FontWeight.w700, height: 1.3));
      case 'ul' || 'ol':
        return _list(e);
      case 'pre':
        return _code(e.textContent.trimRight());
      case 'blockquote':
        return Container(
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: p.border, width: 3)),
          ),
          padding: const EdgeInsets.only(left: 12),
          child: DefaultTextStyle.merge(
            style: TextStyle(color: p.mutedForeground),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: _blocks(kids)),
          ),
        );
      case 'table':
        return _table(e);
      case 'hr':
        return Divider(color: p.border, height: 12);
      default:
        return _words(kids);
    }
  }

  Widget _list(md.Element e) {
    final p = Paper.of(context);
    var n = int.tryParse(e.attributes['start'] ?? '') ?? 1;
    final rows = <Widget>[];
    for (final li in (e.children ?? const <md.Node>[]).whereType<md.Element>()) {
      final number = e.tag == 'ol' ? '${n++}.' : null;
      // The line itself is pressed; a list inside it has lines of its own.
      final own = [
        ...?li.children?.where((k) => k is! md.Element || !const {'ul', 'ol'}.contains(k.tag)),
      ];
      final inner = [
        ...?li.children?.where((k) => k is md.Element && const {'ul', 'ol'}.contains(k.tag)),
      ];
      final box = own.whereType<md.Element>().where((k) => k.tag == 'input').firstOrNull;
      final said = own.map((k) => k.textContent).join().trim();
      final quote = widget.pressed.line;
      rows.add(
        InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: quote == null || said.isEmpty ? null : () => quote(said, number),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 2),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                ConstrainedBox(
                  constraints: const BoxConstraints(minWidth: 26),
                  child: Text(
                    number ??
                        (box == null
                            ? '•'
                            : box.attributes.containsKey('checked')
                            ? '[x]'
                            : '[ ]'),
                    textAlign: TextAlign.center,
                    style: TextStyle(color: p.mutedForeground),
                  ),
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: _blocks(own)),
                ),
              ],
            ),
          ),
        ),
      );
      for (final i in inner) {
        rows.add(Padding(padding: const EdgeInsets.only(left: 32), child: _block(i as md.Element)));
      }
    }
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: rows);
  }

  Widget _code(String text) {
    final p = Paper.of(context);
    return Container(
      width: double.infinity,
      decoration: BoxDecoration(
        color: p.muted,
        border: Border.all(color: p.border),
        borderRadius: BorderRadius.circular(6),
      ),
      child: Stack(
        children: [
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.fromLTRB(14, 12, 80, 12),
            child: Text(
              text,
              softWrap: false,
              style: TextStyle(fontFamily: mono, fontFamilyFallback: fallback, fontSize: 13.5, height: 1.55),
            ),
          ),
          Positioned(right: 4, top: 2, child: _Copy(text)),
        ],
      ),
    );
  }

  Widget _table(md.Element e) {
    final p = Paper.of(context);
    final rows = <md.Element>[];
    void find(md.Element at) {
      for (final k in (at.children ?? const <md.Node>[]).whereType<md.Element>()) {
        k.tag == 'tr' ? rows.add(k) : find(k);
      }
    }

    find(e);
    final width = rows.fold(0, (w, r) => r.children!.length > w ? r.children!.length : w);
    if (width == 0) return const SizedBox();
    return LayoutBuilder(
      builder: (context, box) => SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            minWidth: box.maxWidth,
            maxWidth: width * 260.0 < box.maxWidth ? box.maxWidth : width * 260.0,
          ),
          child: Table(
            border: TableBorder.all(color: p.border, borderRadius: BorderRadius.circular(6)),
            defaultColumnWidth: const IntrinsicColumnWidth(flex: 1),
            children: [
              for (final (n, r) in rows.indexed)
                TableRow(
                  decoration: n == 0 ? BoxDecoration(color: p.muted) : null,
                  children: [
                    for (var c = 0; c < width; c++)
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                        child: c < r.children!.length
                            ? _words(
                                (r.children![c] as md.Element).children ?? const [],
                                TextStyle(fontSize: 15, color: n == 0 ? p.mutedForeground : null),
                              )
                            : const SizedBox(),
                      ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _words(List<md.Node> nodes, [TextStyle? style]) =>
      Text.rich(TextSpan(children: [for (final n in nodes) ..._spans(n, const TextStyle())]), style: style);

  TextStyle _link(TextStyle s, {bool wavy = false}) => s.copyWith(
    decoration: TextDecoration.underline,
    decorationStyle: wavy ? TextDecorationStyle.wavy : TextDecorationStyle.solid,
    decorationColor: Paper.of(context).line,
  );

  List<InlineSpan> _spans(md.Node node, TextStyle s) {
    if (node is md.Text) return _named(node.text, s);
    if (node is! md.Element) return [TextSpan(text: node.textContent, style: s)];
    List<InlineSpan> inside(TextStyle with_) => [
      for (final k in node.children ?? const <md.Node>[]) ..._spans(k, with_),
    ];
    switch (node.tag) {
      case 'strong':
        return inside(s.copyWith(fontWeight: FontWeight.w700));
      case 'em':
        return inside(s.copyWith(fontStyle: FontStyle.italic));
      case 'del':
        return inside(s.copyWith(decoration: TextDecoration.lineThrough));
      case 'br':
        return [const TextSpan(text: '\n')];
      case 'input' || 'img':
        return const [];
      case 'code':
        final text = node.textContent;
        final code = s.copyWith(
          fontFamily: mono,
          fontFamilyFallback: fallback,
          fontSize: 14,
          backgroundColor: Paper.of(context).accent,
        );
        final command = widget.pressed.command;
        // A command is a link wherever it is written, between quotes too.
        if (command != null && RegExp(r'^/[a-z][\w:-]*( .*)?$').hasMatch(text)) {
          return [TextSpan(text: text, style: _link(code), recognizer: _tap(() => command(text)))];
        }
        return [TextSpan(text: text, style: code)];
      case 'a':
        final to = node.attributes['href'] ?? '';
        final open = widget.pressed.address;
        // A file of the Mac is only named here.
        if (open == null || !RegExp(r'^https?://').hasMatch(to)) return inside(s);
        return [TextSpan(text: node.textContent, style: _link(s), recognizer: _tap(() => open(to)))];
      default:
        return inside(s);
    }
  }

  static final _names = RegExp(r'\b(K\d+)(?:-[A-Z0-9][\w-]*)?\b|(?<![\w/])/k0-[a-z]+\b');

  /// Stories and commands in plain words.
  List<InlineSpan> _named(String text, TextStyle s) {
    final out = <InlineSpan>[];
    var at = 0;
    for (final m in _names.allMatches(text)) {
      final word = m[0]!;
      InlineSpan? link;
      if (m[1] != null) {
        final story = widget.pressed.named?.call(m[1]!);
        final open = widget.pressed.story;
        if (story != null && open != null) {
          link = TextSpan(
            children: [
              TextSpan(text: story.name, style: _link(s, wavy: true), recognizer: _tap(() => open(story))),
              WidgetSpan(
                alignment: PlaceholderAlignment.middle,
                child: Padding(padding: const EdgeInsets.only(left: 4), child: Dot(story.stand.colour)),
              ),
            ],
          );
        }
      } else if (widget.pressed.command case final command?) {
        link = TextSpan(text: word, style: _link(s), recognizer: _tap(() => command(word)));
      }
      if (link == null) continue;
      if (m.start > at) out.add(TextSpan(text: text.substring(at, m.start), style: s));
      out.add(link);
      at = m.end;
    }
    if (at < text.length) out.add(TextSpan(text: text.substring(at), style: s));
    return out;
  }
}

class Dot extends StatelessWidget {
  const Dot(this.colour, {super.key});
  final Color colour;
  @override
  Widget build(BuildContext context) => Container(
    width: 9,
    height: 9,
    decoration: BoxDecoration(color: colour, shape: BoxShape.circle),
  );
}

class _Copy extends StatefulWidget {
  const _Copy(this.text);
  final String text;
  @override
  State<_Copy> createState() => _CopyState();
}

class _CopyState extends State<_Copy> {
  bool done = false;
  @override
  Widget build(BuildContext context) => Btn(done ? 'Copied' : 'Copy', () async {
    await Clipboard.setData(ClipboardData(text: widget.text));
    if (mounted) setState(() => done = true);
    await Future<void>.delayed(const Duration(seconds: 2));
    if (mounted) setState(() => done = false);
  }, tight: true);
}
