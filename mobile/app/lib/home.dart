import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'drive.dart';
import 'look.dart';
import 'markdown.dart';
import 'model.dart';
import 'talk.dart';
import 'voice.dart';

const _numbers = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];

/// The strip of the phone: k0 first, the tab that holds everything, then the sessions by their keys.
class Strip extends StatelessWidget {
  const Strip(this.k0, {super.key});
  final K0 k0;

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    final all = k0.live.toList();
    final front = k0.place == Place.session ? k0.story : null;
    return LayoutBuilder(
      builder: (context, box) {
        final room = ((box.maxWidth - 100) / 76).floor().clamp(1, 12);
        var shown = all.take(room).toList();
        if (front != null && !shown.any((s) => s.id == front.id)) shown = [...all.take(room - 1), front];
        final more = all.length - shown.length;
        Widget tab(Widget child, {required bool on, Color? fill, required VoidCallback tap, required String says}) =>
            Semantics(
              button: true,
              selected: on,
              label: says,
              excludeSemantics: true,
              child: Material(
                color: on ? fill ?? p.background : Colors.transparent,
                borderRadius: const BorderRadius.vertical(top: Radius.circular(9)),
                child: InkWell(
                  onTap: tap,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: 44, minWidth: 44),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 9),
                      child: Center(widthFactor: 1, child: child),
                    ),
                  ),
                ),
              ),
            );
        const size = 14.0;
        return Container(
          color: p.titleBar,
          padding: const EdgeInsets.fromLTRB(10, 4, 10, 0),
          child: Row(
            children: [
              tab(
                Text(
                  'k0',
                  style: TextStyle(fontSize: size, fontWeight: front == null ? FontWeight.w700 : FontWeight.w400),
                ),
                on: front == null,
                tap: () => k0.go(Place.home),
                says: 'Who waits for you',
              ),
              for (final s in shown)
                tab(
                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (s != front) ...[Dot(s.colour), const SizedBox(width: 6)],
                      Text(
                        s.key,
                        style: TextStyle(
                          fontSize: size,
                          color: s == front ? ink : null,
                          fontWeight: s == front ? FontWeight.w700 : FontWeight.w400,
                        ),
                      ),
                    ],
                  ),
                  on: s == front,
                  fill: s.colour,
                  tap: () => k0.go(Place.session, s.session),
                  says: '${s.name}, ${s.label}',
                ),
              if (more > 0)
                tab(
                  Text('+$more', style: quiet(context, size)),
                  on: false,
                  tap: () => k0.go(Place.home),
                  says: '$more more sessions',
                ),
            ],
          ),
        );
      },
    );
  }
}

/// A note of the board: whose it is, where it stands, and what it wants in one line.
class Note extends StatelessWidget {
  const Note(
    this.k0,
    this.story, {
    super.key,
    this.slim = false,
    this.labels = false,
    this.mic = false,
    this.here = false,
  });
  final K0 k0;
  final Story story;
  final bool slim, labels, mic, here;

  Future<void> _tap(BuildContext context) async {
    if (story.session != null) return k0.go(Place.session, story.session);
    final x = await pickStep(context, story, all: false);
    if (x != null) await startStory(k0, story, x);
  }

  Future<void> _speak(BuildContext context) async {
    final id = story.session!;
    final said = await listen(context, k0, id);
    if (said == null || said.isEmpty) return;
    // Into the box, to be read before it goes.
    k0.drafts[id] = joined(k0.drafts[id] ?? '', said);
    k0.keepDrafts();
    k0.go(Place.session, id);
  }

  @override
  Widget build(BuildContext context) {
    const faint = Color(0x9e000000), dark = Color(0xff2b2b2b);
    final speaks = mic && story.stand == Stand.turn && k0.canWrite && k0.voice && story.here;
    Widget label(String text, {bool filled = false, IconData? icon}) => Container(
      margin: const EdgeInsets.only(right: 7, top: 5),
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: BoxDecoration(
        color: filled ? const Color(0x0f000000) : null,
        border: Border.all(color: filled ? Colors.transparent : const Color(0x66000000)),
        borderRadius: BorderRadius.circular(4),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon != null)
            Padding(
              padding: const EdgeInsets.only(right: 4),
              child: Icon(icon, size: 14, color: faint),
            ),
          // The icon alone needs a pointer to say its word, and a phone has none.
          Flexible(
            child: Text(text, style: const TextStyle(fontSize: 12, color: faint)),
          ),
        ],
      ),
    );
    return Padding(
      padding: EdgeInsets.only(bottom: slim ? 9 : 12),
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: here
              ? Border.all(color: Paper.of(context).foreground, width: 3, strokeAlign: BorderSide.strokeAlignOutside)
              : null,
          boxShadow: const [
            BoxShadow(color: Color(0x1f000000), blurRadius: 2, offset: Offset(0, 1)),
            BoxShadow(color: Color(0x1a000000), blurRadius: 12, offset: Offset(0, 5)),
          ],
        ),
        child: Material(
          color: story.colour,
          borderRadius: BorderRadius.circular(2),
          child: InkWell(
            onTap: () => _tap(context),
            child: Padding(
              padding: EdgeInsets.fromLTRB(14, slim ? 9 : 11, 14, slim ? 10 : 13),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Text(
                              story.key,
                              style: TextStyle(
                                fontFamily: mono,
                                fontFamilyFallback: fallback,
                                fontSize: 13.5,
                                fontWeight: FontWeight.w700,
                                color: faint,
                              ),
                            ),
                            const SizedBox(width: 8),
                            Text(story.label, style: const TextStyle(fontSize: 14, color: faint)),
                            const SizedBox(width: 8),
                            Expanded(
                              child: Text(
                                '${story.repo}${story.since > 0 ? ' · ${ago(story.since, K0.now)}' : ''}',
                                textAlign: TextAlign.right,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(fontSize: 14, color: faint),
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 2),
                        Text(
                          story.title,
                          style: TextStyle(
                            fontSize: slim ? 16 : 17.5,
                            height: 1.3,
                            fontWeight: FontWeight.w600,
                            color: dark,
                          ),
                        ),
                        if (story.line.isNotEmpty)
                          Padding(
                            padding: EdgeInsets.only(top: slim ? 1 : 4),
                            child: Text(
                              story.line,
                              maxLines: slim ? 2 : 4,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(fontSize: slim ? 14.5 : 15.5, height: 1.4, color: slim ? faint : dark),
                            ),
                          ),
                        if (labels && (story.type ?? story.module) != null)
                          Wrap(
                            children: [
                              if (story.type case final t?) label(t, icon: iconOf(t)),
                              if (story.module case final m?) label(m, filled: true),
                            ],
                          ),
                      ],
                    ),
                  ),
                  if (speaks) ...[
                    const SizedBox(width: 10),
                    Theme(
                      data: theme(Brightness.light),
                      child: Mic(() => _speak(context), size: 46, label: 'Speak to ${story.name}'),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The first screen, and beside a session where there is room: who waits, and every story.
class Home extends StatelessWidget {
  const Home(this.k0, {super.key, required this.wide});
  final K0 k0;
  final bool wide;

  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context), stories = k0.place == Place.stories;
    final waiting = k0.waiting.toList(), rest = k0.live.where((s) => !s.stand.waits).toList();
    Widget tab(String label, bool on, Place to) => Expanded(
      child: Semantics(
        selected: on,
        button: true,
        child: Material(
          color: on ? p.foreground : Colors.transparent,
          borderRadius: BorderRadius.circular(999),
          child: InkWell(
            borderRadius: BorderRadius.circular(999),
            onTap: () => k0.go(to),
            child: SizedBox(
              height: 44,
              child: Center(
                child: Text(
                  label,
                  style: TextStyle(
                    fontSize: 14,
                    fontWeight: FontWeight.w600,
                    color: on ? p.background : p.mutedForeground,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    Widget group(String text) => Padding(
      padding: const EdgeInsets.fromLTRB(2, 10, 2, 8),
      child: Text(text, style: quiet(context, 15).copyWith(fontWeight: FontWeight.w600)),
    );
    bool here(Story s) => wide && k0.story?.id == s.id;
    final n = waiting.length;
    final head = n > 0
        ? '${n < 10 ? _numbers[n] : n} ${n > 1 ? 'sessions wait' : 'session waits'} for you'
        : rest.any((s) => s.stand == Stand.work || s.stand == Stand.planning)
        ? 'Nothing waits for you. Claude is at work.'
        : 'Nothing waits for you.';
    final body = stories
        ? [
            Btn('New story', k0.canWrite ? () => k0.go(Place.fresh) : null, kind: Kind.primary, full: true),
            const SizedBox(height: 8),
            for (final repo
                in (k0.stories.map((s) => s.repo).toSet().toList()
                  ..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase())))) ...[
              group(repo),
              for (final s
                  in k0.stories.where((s) => s.repo == repo).toList()..sort(
                    (a, b) => a.stand != b.stand ? a.stand.index.compareTo(b.stand.index) : b.id.compareTo(a.id),
                  ))
                Note(k0, s, slim: true, labels: true, here: here(s)),
            ],
          ]
        : [
            Padding(
              padding: const EdgeInsets.fromLTRB(2, 2, 2, 14),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Text(head, style: const TextStyle(fontSize: 25, height: 1.2, fontWeight: FontWeight.w700)),
                  ),
                  if (canDrive) ...[const SizedBox(width: 10), Btn('Drive', () => k0.go(Place.drive))],
                ],
              ),
            ),
            for (final s in waiting) Note(k0, s, mic: true, here: here(s)),
            if (rest.isNotEmpty) group('Nothing to do here'),
            for (final s in rest) Note(k0, s, slim: true, here: here(s)),
            Align(alignment: Alignment.centerLeft, child: Quiet('Connection to your Mac', () => k0.go(Place.door))),
          ];
    return RefreshIndicator(
      onRefresh: k0.look,
      child: ListView(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 24),
        children: [
          Container(
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              border: Border.all(color: p.border),
              borderRadius: BorderRadius.circular(999),
            ),
            child: Row(
              children: [
                tab('Waiting${n > 0 ? ' $n' : ''}', !stories, Place.home),
                tab('Stories', stories, Place.stories),
              ],
            ),
          ),
          const SizedBox(height: 16),
          if (!k0.awake) Gone(k0),
          if (k0.awake && !k0.open)
            _Told('k0 is not open on your Mac', 'You can read, but nothing can be sent until somebody opens it there.'),
          if (k0.trouble case final why?) _Told('That did not work', why, Btn('OK', k0.dismiss)),
          if (k0.told case final news?) _Told('Written down', news, Btn('OK', k0.dismiss)),
          if (k0.awake)
            ...body
          else
            Opacity(
              opacity: .55,
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: body),
            ),
        ],
      ),
    );
  }
}

class _Told extends StatelessWidget {
  const _Told(this.title, this.text, [this.more]);
  final String title, text;
  final Widget? more;
  @override
  Widget build(BuildContext context) {
    final p = Paper.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: 16),
      padding: const EdgeInsets.all(13),
      width: double.infinity,
      decoration: BoxDecoration(
        border: Border(
          left: BorderSide(color: p.mutedForeground, width: 4),
          top: BorderSide(color: p.border),
          right: BorderSide(color: p.border),
          bottom: BorderSide(color: p.border),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: const TextStyle(fontWeight: FontWeight.w700)),
          Text(text, style: const TextStyle(fontSize: 15)),
          if (more != null) Padding(padding: const EdgeInsets.only(top: 10), child: more),
        ],
      ),
    );
  }
}

/// The Mac does not answer: how things stood, and since when.
class Gone extends StatelessWidget {
  const Gone(this.k0, {super.key});
  final K0 k0;
  @override
  Widget build(BuildContext context) => _Told(
    'Your Mac isn’t answering',
    'It may be asleep, switched off or offline.${k0.heard == 0 ? '' : ' This is how things stood ${ago(k0.heard, K0.now) == 'now' ? 'a moment' : ago(k0.heard, K0.now)} ago.'}',
    Btn('Try again', k0.look),
  );
}

/// A new story: said, read back, then created.
class Fresh extends StatefulWidget {
  const Fresh(this.k0, {super.key});
  final K0 k0;
  @override
  State<Fresh> createState() => _FreshState();
}

/// The repository named in what was said: spaces, dashes and capitals do not count, and of two that
/// fit (`k0` and `k0-board`) the longer one wins.
Repo? named(String text, List<Repo> repos) {
  String flat(String t) => t.toLowerCase().replaceAll(RegExp(r'[^\p{L}\p{N}]', unicode: true), '');
  final said = flat(text);
  final fit = repos.where((r) => flat(r.name).length > 1 && said.contains(flat(r.name))).toList()
    ..sort((a, b) => flat(b.name).length.compareTo(flat(a.name).length));
  return fit.firstOrNull;
}

class _FreshState extends State<Fresh> {
  late final _text = TextEditingController(text: k0.drafts['new'])..addListener(_kept);
  final _title = TextEditingController();
  late int _landed = k0.landed;

  void _kept() {
    k0.drafts['new'] = _text.text;
    k0.keepDrafts();
  }

  Repo? _repo;
  bool _read = false, _busy = false;
  K0 get k0 => widget.k0;

  @override
  void dispose() {
    _text.dispose();
    _title.dispose();
    super.dispose();
  }

  /// Six words at most, as every title of k0: the first ones that say something.
  static String titleOf(String text) {
    const empty = {
      'the',
      'a',
      'an',
      'to',
      'of',
      'i',
      'we',
      'it',
      'is',
      'and',
      'that',
      'please',
      'want',
      'would',
      'like',
      'so',
      'for',
      'in',
      'on',
      'il',
      'lo',
      'la',
      'gli',
      'le',
      'un',
      'una',
      'uno',
      'di',
      'da',
      'del',
      'della',
      'che',
      'e',
      'ed',
      'allora',
      'vorrei',
      'voglio',
      'per',
      'con',
      'è',
      'ok',
      'mi',
      'ci',
      'si',
      'al',
      'alla',
      'nel',
      'nella',
      'sul',
      'sulla',
    };
    final words = RegExp(r'[\p{L}\p{N}]+', unicode: true).allMatches(text).map((m) => m[0]!).toList();
    final full = words.where((w) => !empty.contains(w.toLowerCase())).take(6).toList();
    return (full.isEmpty ? words.take(6) : full).map((w) => w[0].toUpperCase() + w.substring(1)).join(' ');
  }

  void _on() {
    _title.text = titleOf(_text.text);
    // Where the last thing happened is the likeliest place for the next.
    final last = k0.story ?? k0.live.firstOrNull ?? k0.stories.firstOrNull;
    _repo =
        named(_text.text, k0.repos) ??
        _repo ??
        k0.repos.where((r) => r.path == last?.raw['repo_path']).firstOrNull ??
        k0.repos.firstOrNull;
    setState(() => _read = true);
  }

  Future<void> _speak() async {
    final said = await listen(context, k0, 'new');
    if (said == null || said.isEmpty || !mounted) return;
    _text.text = joined(_text.text, said);
    _on();
  }

  Future<void> _create({required bool plan}) async {
    setState(() => _busy = true);
    await k0.tried(() async {
      final made = await k0.mac.ask(
        'POST',
        '/api/story',
        body: {'title': _title.text, 'text': _text.text.trim(), 'repo_path': _repo!.path},
        wait: const Duration(seconds: 40),
      );
      await k0.look();
      _text.clear();
      k0.go(Place.stories);
      if (!plan) return;
      final story = k0.stories.where((s) => s.id == made['id']).firstOrNull;
      if (story != null) await startStory(k0, story, steps[1]);
    });
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    // Words said earlier land here when the Mac has written them down.
    if (_landed != k0.landed) {
      _landed = k0.landed;
      if ((k0.drafts['new'] ?? '') != _text.text) _text.text = k0.drafts['new'] ?? '';
    }
    const big = TextStyle(fontSize: 23, height: 1.25, fontWeight: FontWeight.w700),
        strong = TextStyle(fontSize: 15, fontWeight: FontWeight.w600);
    final p = Paper.of(context);
    Widget gap([double h = 14]) => SizedBox(height: h);
    final trouble = k0.trouble;
    return ListView(
      padding: const EdgeInsets.all(18),
      children: [
        if (!_read) ...[
          const Text('What do you want done?', style: big),
          if (k0.voice) ...[
            gap(34),
            Center(child: Mic(k0.canWrite ? _speak : null, size: 120, label: 'Say what you want')),
            gap(12),
            Text('Tap and say it in your own words', textAlign: TextAlign.center, style: quiet(context)),
            gap(20),
          ],
          Text(k0.voice ? 'Or write it' : 'Write it', style: strong),
          gap(6),
          TextField(controller: _text, minLines: 4, maxLines: 10, onChanged: (_) => setState(() {})),
          gap(),
          Btn('Continue', _text.text.trim().isEmpty ? null : _on, kind: Kind.primary, full: true),
        ] else ...[
          const Text('Is this right?', style: big),
          gap(),
          const Text('Title', style: strong),
          gap(6),
          TextField(
            controller: _title,
            onChanged: (_) => setState(() {}),
            style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600),
          ),
          gap(),
          const Text('What it is', style: strong),
          gap(6),
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(child: TextField(controller: _text, minLines: 4, maxLines: 12)),
              if (k0.voice) ...[
                const SizedBox(width: 8),
                Mic(
                  k0.canWrite
                      ? () async {
                          final said = await listen(context, k0, 'new');
                          if (said == null || !mounted) return;
                          _text.text = joined(_text.text, said);
                          setState(() => _repo = named(_text.text, k0.repos) ?? _repo);
                        }
                      : null,
                  size: 44,
                  plain: true,
                ),
              ],
            ],
          ),
          gap(),
          const Text('Repository', style: strong),
          gap(6),
          // One line, already on the one that was named; the whole list only when it is opened.
          DropdownButtonFormField<Repo>(
            initialValue: _repo,
            key: ValueKey(_repo?.path),
            isExpanded: true,
            items: [
              for (final r in k0.repos)
                DropdownMenuItem(
                  value: r,
                  child: Text(r.name, overflow: TextOverflow.ellipsis),
                ),
            ],
            onChanged: (r) => setState(() => _repo = r),
          ),
          gap(20),
          if (trouble != null)
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Text(trouble, style: TextStyle(color: p.danger)),
            ),
          Btn('Create and start planning', _ready ? () => _create(plan: true) : null, kind: Kind.primary, full: true),
          gap(8),
          Btn('Only create', _ready ? () => _create(plan: false) : null, full: true),
        ],
        gap(8),
        Btn('Cancel', _busy ? null : () => k0.go(Place.stories), full: true),
      ],
    );
  }

  bool get _ready => !_busy && k0.canWrite && _repo != null && _title.text.trim().isNotEmpty;
}
