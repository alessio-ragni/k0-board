import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'look.dart';
import 'markdown.dart';
import 'model.dart';
import 'session.dart';
import 'voice.dart';

/// A command after what is already written, which stays; never twice, and one written without its
/// story takes it. The Mac's is `joined` in `engine/src/commands.rs`.
String withCommand(String before, String command) {
  final written = before.trimRight();
  var rest = before;
  for (final end in [command, command.split(' ').first]) {
    if (!written.endsWith(end)) continue;
    final cut = written.substring(0, written.length - end.length);
    if (cut.isNotEmpty && cut.trimRight() == cut) continue;
    rest = cut;
    break;
  }
  if (rest.trim().isEmpty) return command;
  return rest.trimRight() == rest ? '$rest $command' : '$rest$command';
}

/// A step of a story, as the window lists them (`app/src/session_view.rs`).
class StoryStep {
  const StoryStep(this.number, this.name, this.command, this.about, {this.optional = false});
  final String number, name, command, about;
  final bool optional;
}

const steps = [
  StoryStep('1', 'Discuss', 'k0-discuss', 'Talk it through first, when the idea is still vague.', optional: true),
  StoryStep(
    '2',
    'Plan',
    'k0-plan',
    'Asks you what it needs to know, then writes the plan. It can go straight on to the work.',
  ),
  StoryStep('3', 'Work', 'k0-work', 'Does what the plan says, in this session.'),
  StoryStep(
    '3',
    'Ultrawork',
    'k0-ultrawork',
    'The same for something complex: this session leads, agents do the work. Writes the plan if there is none.',
    optional: true,
  ),
];
const closing = [
  StoryStep('4', 'Verify', 'k0-verify', 'Checks the work against what you decided.'),
  StoryStep('5', 'Done', 'k0-done', 'Closes the story when the session has finished.'),
];

StoryStep nextOf(Story s) => steps.firstWhere((x) => x.name == (s.planned ? 'Work' : 'Plan'));

/// The steps in order, the next one marked: from the arrow beside Next, and from a story's note.
Future<StoryStep?> pickStep(BuildContext context, Story s, {required bool all}) => showModalBottomSheet<StoryStep>(
  context: context,
  isScrollControlled: true,
  backgroundColor: Colors.transparent,
  constraints: const BoxConstraints(maxWidth: 640),
  builder: (context) {
    final p = Paper.of(context);
    return Material(
      color: p.background,
      borderRadius: const BorderRadius.vertical(top: Radius.circular(20)),
      child: SafeArea(
        top: false,
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 20, 16, 16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(s.name, style: const TextStyle(fontSize: 19, fontWeight: FontWeight.w700)),
              if (!all) ...[
                const SizedBox(height: 6),
                Text(s.about),
                Text('${s.repo} · ${s.state}', style: quiet(context)),
              ],
              const SizedBox(height: 8),
              for (final x in [...steps, if (all) ...closing])
                Material(
                  color: x == nextOf(s) ? p.accent : Colors.transparent,
                  borderRadius: BorderRadius.circular(8),
                  child: InkWell(
                    borderRadius: BorderRadius.circular(8),
                    onTap: () => Navigator.pop(context, x),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(x.number, style: quiet(context, 16)),
                          const SizedBox(width: 14),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text.rich(
                                  TextSpan(
                                    children: [
                                      TextSpan(
                                        text: x.name,
                                        style: const TextStyle(fontWeight: FontWeight.w500),
                                      ),
                                      TextSpan(
                                        text: x == nextOf(s)
                                            ? '   next'
                                            : x.optional
                                            ? '   optional'
                                            : '',
                                        style: quiet(context, 14),
                                      ),
                                    ],
                                  ),
                                ),
                                Text(x.about, style: quiet(context)),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              const SizedBox(height: 10),
              Btn('Close', () => Navigator.pop(context), full: true),
            ],
          ),
        ),
      ),
    );
  },
);

/// What is being answered to one card of questions.
class _Answers {
  _Answers(int n)
    : picked = [for (var i = 0; i < n; i++) <int>{}],
      words = [for (var i = 0; i < n; i++) TextEditingController()],
      focus = [for (var i = 0; i < n; i++) FocusNode()];
  final List<Set<int>> picked;
  final List<TextEditingController> words;
  final List<FocusNode> focus;
  int at = 0;

  void dispose() {
    for (final w in words) {
      w.dispose();
    }
    for (final f in focus) {
      f.dispose();
    }
  }
}

class TalkView extends StatefulWidget {
  const TalkView(this.k0, this.story, this.session, {super.key, required this.wide});
  final K0 k0;
  final Story story;
  final Session session;
  final bool wide;
  @override
  State<TalkView> createState() => _TalkViewState();
}

class _TalkViewState extends State<TalkView> {
  late final TextEditingController _box = TextEditingController(text: k0.drafts[session.id]);
  final _focus = FocusNode();
  final _scroll = ScrollController();
  final _why = TextEditingController();
  final _whyFocus = FocusNode();
  final Map<String, _Answers> _answers = {};
  final Set<int> _open = {};
  Timer? _second;

  /// Written while a card waits: it goes once the card has its answer.
  String? _queued;
  bool _sending = false;

  K0 get k0 => widget.k0;
  Session get session => widget.session;
  Story get story => widget.story;
  bool get wide => widget.wide;

  Map<String, dynamic>? get ask {
    final at = session.around['open'] as int?;
    return at == null || at >= session.items.length ? null : session.items[at];
  }

  String get phase => session.around['phase'] as String? ?? '';

  /// What the session says of itself once it is heard; until then, what the list says.
  Stand get stand => session.items.isEmpty && session.around.isEmpty ? story.stand : Stand.of(session.around['state']);
  bool get can => k0.canWrite && story.here;

  @override
  void initState() {
    super.initState();
    _box.addListener(_typed);
    session.addListener(_news);
    _second = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted && stand == Stand.work) setState(() {});
    });
  }

  void _typed() {
    k0.drafts[session.id] = _box.text;
    k0.keepDrafts();
    setState(() {});
  }

  /// Words said earlier, which reached the Mac only now, are already in the draft: the box shows them.
  late int _landed = k0.landed;
  void _takeLanded() {
    if (_landed == k0.landed) return;
    _landed = k0.landed;
    final now = k0.drafts[session.id] ?? '';
    if (now != _box.text) {
      _box.value = TextEditingValue(
        text: now,
        selection: TextSelection.collapsed(offset: now.length),
      );
    }
  }

  void _news() {
    unawaited(_flush());
    setState(() {});
  }

  /// What waits for the answer goes once there is nothing left to answer and nothing on its way. It
  /// stays in sight until the Mac has taken it.
  Future<void> _flush() async {
    final text = _queued;
    if (text == null || ask != null || !session.linked || _sending) return;
    if (await _op({'op': 'say', 'text': text}) && mounted) setState(() => _queued = null);
  }

  @override
  void dispose() {
    _second?.cancel();
    session.removeListener(_news);
    _box.dispose();
    _focus.dispose();
    _scroll.dispose();
    _why.dispose();
    _whyFocus.dispose();
    for (final a in _answers.values) {
      a.dispose();
    }
    super.dispose();
  }

  Future<bool> _op(Map<String, dynamic> op) async {
    if (_sending) return false;
    setState(() => _sending = true);
    final done = await k0.tried(() => session.send(op));
    if (mounted) setState(() => _sending = false);
    if (done && mounted && op['text'] != _queued) unawaited(_flush());
    return done;
  }

  Future<void> _send() async {
    final text = _box.text.trim();
    if (text.isEmpty) return;
    final card = ask;
    // What is written under a question or a permission is not its answer. Under a plan it is what should change.
    if (card != null && card['ask'] != 'plan') {
      setState(() => _queued = [?_queued, text].join('\n\n'));
      _box.clear();
      return;
    }
    final value = RegExp(r'^/(model|effort)\s+(\S+)$').firstMatch(text);
    final op = value != null ? {'op': value[1], value[1]!: value[2]} : {'op': 'say', 'text': text};
    if (await _op(op)) {
      _box.clear();
      if (_scroll.hasClients) _scroll.jumpTo(0);
    }
  }

  /// A step goes with what the box says, in one message.
  Future<void> _step(StoryStep x) async {
    if (_sending) return;
    _fill(withCommand(_box.text, '/${x.command} ${story.key}'));
    await _send();
  }

  void _fill(String text) {
    _box.text = text;
    _box.selection = TextSelection.collapsed(offset: text.length);
  }

  Future<void> _every() async {
    final x = await pickStep(context, story, all: !wide);
    if (x != null) await _step(x);
  }

  Future<void> _speak(TextEditingController into) async {
    final said = await listen(context, k0, session.id);
    if (said == null || said.isEmpty || !mounted) return;
    into.text = joined(into.text, said);
    into.selection = TextSelection.collapsed(offset: into.text.length);
  }

  VoidCallback? _mic(TextEditingController into) => can && k0.voice ? () => _speak(into) : null;

  // ── The conversation ───────────────────────────────────────────────────────

  late final _pressed = Pressed(
    named: k0.byKey,
    story: (s) async {
      if (s.session != null) return k0.go(Place.session, s.session);
      final x = await pickStep(context, s, all: false);
      if (x != null) await startStory(k0, s, x);
    },
    command: (c) {
      _fill('${withCommand(_box.text, c)} ');
      _focus.requestFocus();
    },
    address: (a) => launchUrl(Uri.parse(a), mode: LaunchMode.externalApplication),
    line: (text, number) {
      if (!can) return;
      final quoted = session.core({'do': 'quote', 'text': text, 'number': number})['text'] as String;
      final before = _box.text.trimRight();
      _box.text = '${before.isEmpty ? '' : '$before\n\n'}${quoted.trimRight()}\n\n';
      _box.selection = TextSelection.collapsed(offset: _box.text.length);
    },
  );

  /// The items as they are drawn: a run of steps is one line.
  List<Object> get _rows {
    final out = <Object>[];
    for (final (n, item) in session.items.indexed) {
      if (item['kind'] == 'tool') {
        if (out.lastOrNull case final List<int> run) {
          run.add(n);
        } else {
          out.add([n]);
        }
      } else {
        out.add(n);
      }
    }
    return out;
  }

  Widget _row(Object row) {
    if (row is List<int>) return _run(row);
    final n = row as int, item = session.items[n];
    return switch (item['kind']) {
      'you' => _you(n, item),
      'claude' => ClaudeText(item['text'] as String, pressed: _pressed),
      'ask' => item['answered'] == null ? _card(item) : _settled(item),
      _ => Text(
        item['text'] as String? ?? '',
        style: TextStyle(color: item['bad'] == true ? Paper.of(context).danger : Paper.of(context).mutedForeground),
      ),
    };
  }

  Widget _you(int n, Map<String, dynamic> item) {
    final p = Paper.of(context);
    final pictures = item['pictures'] as int? ?? 0;
    final text = [
      if (pictures > 0) '[$pictures picture${pictures == 1 ? '' : 's'}]',
      item['text'] as String,
    ].join(' ').trim();
    final open = _open.contains(n);
    // The k0 action it ends with is always in sight, however long the words before it.
    final action = open ? null : RegExp(r'(?:^|\s)(/k0-[a-z-]+(?:\s+K\d+)?)\s*$').firstMatch(text)?[1];
    final words = action == null ? text : text.substring(0, text.lastIndexOf(action)).trimRight();
    return Align(
      alignment: Alignment.centerRight,
      child: FractionallySizedBox(
        widthFactor: .86,
        alignment: Alignment.centerRight,
        child: Align(
          alignment: Alignment.centerRight,
          child: Material(
            color: p.note,
            borderRadius: BorderRadius.circular(9),
            child: InkWell(
              borderRadius: BorderRadius.circular(9),
              onTap: () => setState(() => open ? _open.remove(n) : _open.add(n)),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 8),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (words.isNotEmpty)
                      Text(words, maxLines: open ? null : 3, overflow: open ? null : TextOverflow.ellipsis),
                    if (action != null) Text(action),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _run(List<int> run) {
    final p = Paper.of(context);
    final open = _open.contains(run.first);
    Widget line(Map<String, dynamic> t, {bool first = false}) => Row(
      children: [
        Dot(
          t['state'] == 'running'
              ? Stand.work.colour
              : t['state'] == 'failed'
              ? p.danger
              : const Color(0xff58b27a),
        ),
        const SizedBox(width: 8),
        Text('${t['name']}', style: quiet(context)),
        const SizedBox(width: 8),
        Flexible(
          child: Text('${t['about']}', maxLines: 1, overflow: TextOverflow.ellipsis, style: quiet(context)),
        ),
        if (first && run.length > 1) Text('  · ${run.length} steps', style: quiet(context)),
      ],
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        InkWell(
          onTap: () => setState(() => open ? _open.remove(run.first) : _open.add(run.first)),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 32),
            child: Row(
              children: [
                Icon(open ? Icons.arrow_drop_down : Icons.arrow_right, size: 20, color: p.mutedForeground),
                Expanded(child: line(session.items[run.last], first: true)),
              ],
            ),
          ),
        ),
        if (open)
          Container(
            margin: const EdgeInsets.only(left: 9),
            padding: const EdgeInsets.only(left: 12),
            decoration: BoxDecoration(
              border: Border(left: BorderSide(color: p.border, width: 2)),
            ),
            child: Column(
              children: [
                for (final n in run)
                  Padding(padding: const EdgeInsets.symmetric(vertical: 3), child: line(session.items[n])),
              ],
            ),
          ),
      ],
    );
  }

  Widget _frame(List<Widget> children, {Color? edge}) => Container(
    width: double.infinity,
    padding: const EdgeInsets.all(14),
    decoration: BoxDecoration(
      border: Border.all(color: edge ?? Paper.of(context).border, width: edge == null ? 1 : 1.5),
      borderRadius: BorderRadius.circular(10),
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (n, c) in children.indexed)
          Padding(
            padding: EdgeInsets.only(top: n == 0 ? 0 : 10),
            child: c,
          ),
      ],
    ),
  );

  /// An answered card: the answers alone, the questions have done their work.
  Widget _settled(Map<String, dynamic> a) {
    final said = a['ask'] == 'questions'
        ? [
            for (final q in (a['questions'] as List).cast<Map<String, dynamic>>())
              if (q['answer'] case final String answer when answer.trim().isNotEmpty) answer,
          ]
        : <String>[];
    return _frame([
      for (final line in said.isEmpty ? ['${a['answered']}'] : said)
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('→ ', style: quiet(context, 16)),
            Expanded(child: Text(line)),
          ],
        ),
    ]);
  }

  Widget _card(Map<String, dynamic> a) => switch (a['ask']) {
    'questions' => _questions(a),
    'plan' => _frame([ClaudeText(a['plan'] as String, pressed: _pressed)], edge: Stand.approve.colour),
    _ => _permission(a),
  };

  Widget _permission(Map<String, dynamic> a) {
    final p = Paper.of(context);
    void allow({required bool remember}) => _op({'op': 'approve', 'id': a['id'], 'remember': remember});
    return _frame([
      Text('Claude wants to use ${a['tool']}', style: const TextStyle(fontWeight: FontWeight.w700)),
      if ('${a['about']}'.isNotEmpty) Text('${a['about']}'),
      if ('${a['detail']}'.isNotEmpty)
        Container(
          width: double.infinity,
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(color: p.muted, borderRadius: BorderRadius.circular(7)),
          child: Text(
            '${a['detail']}',
            style: TextStyle(fontFamily: mono, fontFamilyFallback: fallback, fontSize: 14),
          ),
        ),
      Btn('Allow', can ? () => allow(remember: false) : null, kind: Kind.primary, full: true),
      Row(
        children: [
          if (a['remember'] == true) ...[
            Expanded(child: Btn('Allow from now on', can ? () => allow(remember: true) : null, full: true)),
            const SizedBox(width: 8),
          ],
          Expanded(
            child: Btn(
              'No',
              can
                  ? () async {
                      if (await _op({'op': 'reject', 'id': a['id'], 'why': _why.text.trim()})) _why.clear();
                    }
                  : null,
              full: true,
            ),
          ),
        ],
      ),
      _words(_why, _whyFocus, 'Why not, or what to do instead'),
    ], edge: Stand.approve.colour);
  }

  /// One's own words on a card: the same box as the message's, for something Claude reads as an answer.
  Widget _words(TextEditingController into, FocusNode focus, String hint) => _writing(
    into,
    focus,
    hint,
    answer: true,
    side: Mic(_mic(into), size: 44, plain: true),
  );

  /// The box one writes to Claude in, wherever it stands: over it the list for what is being typed,
  /// beside it what sends or listens. `edge` is the colour round it, when it has one of its own.
  Widget _writing(
    TextEditingController into,
    FocusNode focus,
    String hint, {
    required Widget side,
    bool answer = false,
    Color? edge,
  }) {
    final border = edge == null
        ? null
        : OutlineInputBorder(
            borderRadius: BorderRadius.circular(8),
            borderSide: BorderSide(color: edge, width: 2),
          );
    final list = _list(into, focus, answer);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (list != null) Padding(padding: const EdgeInsets.only(bottom: 8), child: list),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: TextField(
                controller: into,
                focusNode: focus,
                minLines: 1,
                maxLines: 7,
                enabled: !answer || can,
                textCapitalization: TextCapitalization.sentences,
                onChanged: answer ? (_) => setState(() {}) : null,
                decoration: InputDecoration(hintText: hint, enabledBorder: border, focusedBorder: border),
              ),
            ),
            const SizedBox(width: 9),
            side,
          ],
        ),
      ],
    );
  }

  _Answers _of(Map<String, dynamic> a) =>
      _answers.putIfAbsent(a['id'] as String, () => _Answers((a['questions'] as List).length));

  List<String> _said(Map<String, dynamic> a) {
    final mine = _of(a);
    return [
      for (final (n, q) in (a['questions'] as List).cast<Map<String, dynamic>>().indexed)
        [
          (mine.picked[n].toList()..sort()).map((c) => (q['choices'] as List)[c]['label']).join(', '),
          mine.words[n].text.trim(),
        ].where((t) => t.isNotEmpty).join(' — '),
    ];
  }

  /// Every question has its answer, a choice or words: until then Answer is not there.
  bool _answerable(Map<String, dynamic> a) => _said(a).every((t) => t.isNotEmpty);

  /// The next question without an answer: after this one, then from the first.
  int? _missing(Map<String, dynamic> a) {
    final said = _said(a), at = _of(a).at;
    for (var n = 1; n < said.length; n++) {
      final q = (at + n) % said.length;
      if (said[q].isEmpty) return q;
    }
    return null;
  }

  Future<void> _answer(Map<String, dynamic> a) async {
    if (!_answerable(a)) return;
    final questions = (a['questions'] as List).cast<Map<String, dynamic>>();
    await _op({
      'op': 'answer',
      'id': a['id'],
      'answers': [
        for (final (n, said) in _said(a).indexed) [questions[n]['text'], said],
      ],
    });
  }

  Widget _questions(Map<String, dynamic> a) {
    final questions = (a['questions'] as List).cast<Map<String, dynamic>>();
    final mine = _of(a), said = _said(a), p = Paper.of(context);
    final next = _missing(a);
    return _frame([
      for (final (n, q) in questions.indexed)
        if (n != mine.at)
          InkWell(
            onTap: () => setState(() => mine.at = n),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 44),
              child: Row(
                children: [
                  Text('${n + 1}/${questions.length}', style: quiet(context, 14)),
                  const SizedBox(width: 10),
                  Expanded(child: Text('${q['text']}', maxLines: 1, overflow: TextOverflow.ellipsis)),
                  const SizedBox(width: 10),
                  Flexible(child: Text(said[n], maxLines: 1, overflow: TextOverflow.ellipsis)),
                ],
              ),
            ),
          )
        else
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '${questions.length > 1 ? '${n + 1}/${questions.length}  ' : ''}${q['text']}',
                style: const TextStyle(fontWeight: FontWeight.w700),
              ),
              Text(q['many'] == true ? 'pick as many as you like' : 'pick one', style: quiet(context, 14)),
              for (final (c, choice) in (q['choices'] as List).cast<Map<String, dynamic>>().indexed)
                _choice(
                  on: mine.picked[n].contains(c),
                  many: q['many'] == true,
                  label: '${choice['label']}',
                  about: '${choice['about']}',
                  tap: can
                      ? () => setState(() {
                          if (mine.picked[n].remove(c)) return;
                          if (q['many'] != true) mine.picked[n].clear();
                          mine.picked[n].add(c);
                        })
                      : null,
                ),
              const SizedBox(height: 8),
              _words(mine.words[n], mine.focus[n], 'Or answer in your own words'),
            ],
          ),
      if (next != null)
        Btn('Next question →', can ? () => setState(() => mine.at = next) : null, kind: Kind.primary, full: !wide)
      else if (wide && _answerable(a))
        Btn('Answer', can ? () => _answer(a) : null, kind: Kind.primary),
    ], edge: p.border == p.background ? null : Stand.ask.colour);
  }

  Widget _choice({
    required bool on,
    required bool many,
    required String label,
    required String about,
    VoidCallback? tap,
  }) {
    final p = Paper.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Semantics(
        checked: many ? on : null,
        inMutuallyExclusiveGroup: !many,
        selected: many ? null : on,
        child: Material(
          color: on ? p.note : p.background,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(7),
            side: BorderSide(color: on ? p.noteEdge : p.border),
          ),
          child: InkWell(
            borderRadius: BorderRadius.circular(7),
            onTap: tap,
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 46),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Icon(
                      many
                          ? (on ? Icons.check_box_outlined : Icons.check_box_outline_blank)
                          : (on ? Icons.radio_button_checked : Icons.radio_button_off),
                      size: 20,
                      color: on ? p.foreground : p.mutedForeground,
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(label),
                          if (about.isNotEmpty) Text(about, style: quiet(context, 14)),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  // ── The bar ────────────────────────────────────────────────────────────────

  /// Asleep, the colour of its story's note.
  Color get _colour => stand == Stand.off || stand == Stand.none ? story.colour : stand.colour;

  String get _state {
    final label = stand == Stand.none ? Stand.off.label : stand.label;
    return stand == Stand.work && story.since > 0 ? '$label · ${clock(story.since, K0.now)}' : label;
  }

  Widget _bar() {
    final where = Text(
      story.where,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontFamily: mono, fontFamilyFallback: fallback, fontSize: 13, color: ink),
    );
    const strong = TextStyle(color: ink, fontWeight: FontWeight.w700);
    final act = can && ask == null && !story.closed;
    Widget inBar(StoryStep x) => Padding(
      padding: const EdgeInsets.only(left: 8),
      child: Btn(
        x.name,
        act ? () => _step(x) : null,
        fill: Color.alphaBlend(Colors.black.withValues(alpha: .16), _colour),
        front: ink,
        tight: true,
      ),
    );
    return Container(
      width: double.infinity,
      color: _colour,
      padding: EdgeInsets.symmetric(horizontal: wide ? 20 : 16, vertical: wide ? 6 : 9),
      child: wide
          ? Row(
              children: [
                Expanded(
                  child: Row(
                    children: [
                      Flexible(
                        child: Text(story.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: strong),
                      ),
                      const SizedBox(width: 13),
                      Text(_state, style: const TextStyle(color: ink)),
                      const SizedBox(width: 13),
                      Flexible(child: where),
                    ],
                  ),
                ),
                for (final x in closing) inBar(x),
              ],
            )
          : Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(story.name, style: strong.copyWith(fontSize: 17, height: 1.3)),
                Row(
                  children: [
                    Text(_state, style: strong.copyWith(fontSize: 14)),
                    const SizedBox(width: 10),
                    Expanded(child: where),
                  ],
                ),
              ],
            ),
    );
  }

  // ── The box ────────────────────────────────────────────────────────────────

  Widget _note(String title, String text, [Widget? more]) {
    final p = Paper.of(context);
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(13),
      decoration: BoxDecoration(
        color: p.background,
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

  /// Under an @, the other sessions: found by a few letters, in their order.
  List<Map<String, dynamic>> _others(String typed) {
    bool fits(String name) {
      var at = 0;
      for (final c in typed.toLowerCase().split('')) {
        at = name.toLowerCase().indexOf(c, at) + 1;
        if (at == 0) return false;
      }
      return true;
    }

    return [
      for (final s in k0.live)
        if (s.id != story.id && fits(s.name)) {'name': s.name, 'hint': s.repo, 'about': s.label, 'dot': s.colour},
    ];
  }

  /// The list under a slash or an @, for what is being typed in a box: the commands, what one can be
  /// set to, the other sessions. In an answer no setting is offered, and nothing goes by itself.
  Widget? _list(TextEditingController into, FocusNode focus, bool answer) {
    if (!into.text.contains(RegExp('[/@]')) || !focus.hasFocus) return null;
    final cursor = into.selection.isValid ? into.selection.extentOffset : into.text.length;
    final said = session.core({'do': 'typing', 'text': into.text, 'cursor': cursor, 'answer': answer});
    final typed = said['session'] as String?;
    final list = typed != null ? _others(typed) : (said['list'] as List).cast<Map<String, dynamic>>();
    if (list.isEmpty) return null;
    final p = Paper.of(context);
    return Container(
      constraints: const BoxConstraints(maxHeight: 260, maxWidth: 560),
      decoration: BoxDecoration(
        color: p.background,
        border: Border.all(color: p.border),
        borderRadius: BorderRadius.circular(8),
        boxShadow: const [BoxShadow(color: Color(0x2e000000), blurRadius: 26, offset: Offset(0, 8))],
      ),
      child: ListView(
        shrinkWrap: true,
        padding: const EdgeInsets.symmetric(vertical: 5),
        children: [
          for (final (n, c) in list.indexed) ...[
            // Under the most used, a thin line.
            if (n > 0 && n == said['first']) Divider(height: 1, thickness: 1, color: p.border),
            InkWell(
              onTap: () {
                if (said['value'] == true) {
                  final command = RegExp(r'^/\w+').stringMatch(into.text)!;
                  into.text = '$command ${c['name']}';
                  unawaited(_send());
                  return;
                }
                final from = said['from'] as int, to = said['to'] as int;
                final put = '${typed != null ? '@' : '/'}${c['name']} ';
                into.value = TextEditingValue(
                  text: into.text.replaceRange(from, to, put),
                  selection: TextSelection.collapsed(offset: from + put.length),
                );
                setState(() {});
              },
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
                child: Row(
                  children: [
                    SizedBox(width: 22, child: c['on'] == true ? const Icon(Icons.check, size: 16) : null),
                    if (c['dot'] case final Color dot) ...[Dot(dot), const SizedBox(width: 8)],
                    Flexible(
                      flex: typed != null ? 2 : 0,
                      child: Text(
                        '${typed != null || said['value'] == true ? '' : '/'}${c['name']}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const SizedBox(width: 10),
                    Expanded(
                      child: Text(
                        [c['hint'], c['about']].where((t) => '$t'.isNotEmpty).join(' — '),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: quiet(context, 14),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _pin(Map<String, dynamic> a) {
    if (a['ask'] == 'plan') {
      void go(String then) => _op({'op': 'approve_plan', 'id': a['id'], 'then': then});
      final free = Btn("Go, don't ask", can ? () => go('bypassPermissions') : null, kind: Kind.primary, full: !wide);
      final edits = Btn('Go, edits allowed', can ? () => go('acceptEdits') : null, full: !wide);
      final each = Btn(wide ? 'Go, ask me each time' : 'Go, ask me', can ? () => go('default') : null, full: !wide);
      return wide
          ? Row(
              children: [
                free,
                const SizedBox(width: 8),
                edits,
                const SizedBox(width: 8),
                each,
                const SizedBox(width: 12),
                Flexible(
                  child: Text(
                    'or write below what should change',
                    style: quiet(context),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            )
          : Column(
              children: [
                free,
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(child: edits),
                    const SizedBox(width: 8),
                    Expanded(child: each),
                  ],
                ),
              ],
            );
    }
    final questions = (a['questions'] as List).cast<Map<String, dynamic>>(), at = _of(a).at;
    return Row(
      children: [
        if (_answerable(a)) ...[
          Btn('Answer', can ? () => _answer(a) : null, kind: Kind.primary),
          const SizedBox(width: 8),
        ],
        Expanded(
          child: Text(
            'Claude asks: ${questions.length > 1 ? '${at + 1}/${questions.length} ' : ''}${questions[at]['text']}',
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
      ],
    );
  }

  Widget _foot() {
    final p = Paper.of(context);
    if (!story.here) {
      return _note(
        'This session is open in a Terminal',
        'It can only be answered there, on the Mac. What is here is what it has said.',
      );
    }
    if (!k0.awake) {
      return _note(
        'Your Mac isn’t answering',
        'You can read, but not write, until it is back.',
        Btn('Try again', k0.look),
      );
    }
    if (!k0.open) {
      return _note(
        'k0 is not open on your Mac',
        'Its server answers, but the window that runs the sessions is closed.',
      );
    }
    final a = ask, around = session.around;
    final mode = around['mode'] as Map<String, dynamic>?;
    final hint = a == null
        ? 'Write to Claude'
        : a['ask'] == 'plan'
        ? 'What should change'
        : 'Goes after you answer';
    // After a quoted line the box waits for the answer: the big button is still the microphone.
    final ready = _box.text.trim().isNotEmpty && !RegExp(r'(^|\n)>[^\n]*\s*$').hasMatch(_box.text);
    final next = nextOf(story);
    final alive = stand == Stand.work
        ? Row(
            children: [
              Dot(Stand.work.colour),
              const SizedBox(width: 8),
              Flexible(
                child: Text(
                  '${around['doing'] ?? 'Working'}${story.since > 0 ? ' · ${clock(story.since, K0.now)}' : ''}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: quiet(context),
                ),
              ),
            ],
          )
        : null;
    final buttons = <Widget>[
      if (mode != null)
        Btn(
          'Mode: ${mode['label']}',
          () => _op({'op': 'mode', 'mode': mode['flag'] == 'plan' ? 'bypassPermissions' : 'plan'}),
          fill: modeColours[mode['flag']],
          tight: !wide,
        ),
      if (!story.closed)
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Btn(
              'Next: ${next.name}',
              a == null ? () => _step(next) : null,
              tight: !wide,
              shape: const BorderRadius.horizontal(left: Radius.circular(9)),
            ),
            Semantics(
              label: 'Every step',
              child: Btn(
                '',
                a == null ? _every : null,
                icon: Icons.expand_more,
                shape: const BorderRadius.horizontal(right: Radius.circular(9)),
              ),
            ),
          ],
        ),
      if (stand == Stand.work || a != null) Btn('Stop', () => _op({'op': 'stop'}), kind: Kind.red, tight: !wide),
    ];
    final bodies = <Widget>[
      if (a != null && a['ask'] != 'permission') _pin(a),
      if (stand == Stand.stopped)
        Btn('Resume', () => _op({'op': 'say', 'text': around['resume']}), kind: Kind.primary, full: !wide),
      if (_queued != null)
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(color: p.note, borderRadius: BorderRadius.circular(7)),
          child: Row(
            children: [
              Expanded(
                child: Text.rich(
                  TextSpan(
                    children: [
                      const TextSpan(
                        text: 'Queued — goes after you answer  ',
                        style: TextStyle(fontWeight: FontWeight.w700),
                      ),
                      TextSpan(text: _queued),
                    ],
                  ),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Quiet('Cancel', () {
                _box.text = joined(_queued!, _box.text);
                setState(() => _queued = null);
              }),
            ],
          ),
        ),
      if (!wide) ?alive,
      _writing(
        _box,
        _focus,
        hint,
        edge: _colour,
        side: ready || !k0.voice
            ? SizedBox(height: 52, child: Btn('Send', ready && !_sending ? _send : null, kind: Kind.primary))
            : Mic(_mic(_box)),
      ),
      if (wide)
        Row(
          children: [
            for (final b in buttons) Padding(padding: const EdgeInsets.only(right: 8), child: b),
            Expanded(child: alive ?? const SizedBox()),
            Quiet('Effort: ${_capital('${around['effort'] ?? ''}')}', () => _set('/effort ')),
            Quiet('Model: ${_model('${around['model'] ?? ''}')}', () => _set('/model ')),
          ],
        )
      else
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Row(
            children: [for (final b in buttons) Padding(padding: const EdgeInsets.only(right: 6), child: b)],
          ),
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (n, b) in bodies.indexed)
          Padding(
            padding: EdgeInsets.only(top: n == 0 ? 0 : 9),
            child: b,
          ),
      ],
    );
  }

  void _set(String command) {
    _box.text = command;
    _box.selection = TextSelection.collapsed(offset: command.length);
    _focus.requestFocus();
  }

  static String _capital(String t) => t.isEmpty ? '…' : t[0].toUpperCase() + t.substring(1);

  /// `claude-opus-5-5` is Opus 5.5.
  static String _model(String id) {
    final m = RegExp(r'^(?:claude-)?([a-z]+)(?:-(\d+)(?:-(\d{1,2}))?)?').firstMatch(id);
    if (m == null) return '…';
    return '${_capital(m[1]!)}${m[2] == null ? '' : ' ${m[2]}${m[3] == null ? '' : '.${m[3]}'}'}';
  }

  @override
  Widget build(BuildContext context) {
    _takeLanded();
    final p = Paper.of(context), rows = _rows;
    final trouble = k0.trouble;
    return Column(
      children: [
        _bar(),
        Expanded(
          child: session.around.isEmpty
              ? Center(
                  child: Text(
                    k0.awake ? 'Reading the conversation…' : 'Nothing was read yet.',
                    style: quiet(context, 16),
                  ),
                )
              : SelectionArea(
                  child: Align(
                    alignment: Alignment.topCenter,
                    child: ListView.builder(
                      controller: _scroll,
                      reverse: true,
                      // A short conversation begins at the top, a long one is read from its end.
                      shrinkWrap: true,
                      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                      padding: const EdgeInsets.all(16),
                      itemCount: rows.length + 1,
                      itemBuilder: (context, n) => n == rows.length
                          ? (session.cut
                                ? Text(
                                    'What came before is on the Mac.',
                                    textAlign: TextAlign.center,
                                    style: quiet(context),
                                  )
                                : rows.isEmpty
                                ? Text('Say what you want done.', style: quiet(context, 16))
                                : const SizedBox())
                          : Padding(padding: const EdgeInsets.only(bottom: 13), child: _row(rows[rows.length - 1 - n])),
                    ),
                  ),
                ),
        ),
        Container(
          decoration: ask == null
              ? null
              : BoxDecoration(
                  border: Border(top: BorderSide(color: _colour, width: 1.5)),
                ),
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 8),
          child: Column(
            children: [
              if (trouble != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(trouble, style: TextStyle(color: p.danger)),
                      ),
                      Quiet('OK', k0.dismiss),
                    ],
                  ),
                ),
              if (k0.told case final news?)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Row(
                    children: [
                      Expanded(child: Text(news, style: quiet(context, 15))),
                      Quiet('OK', k0.dismiss),
                    ],
                  ),
                ),
              _foot(),
            ],
          ),
        ),
      ],
    );
  }
}

/// A story with no session: the step opens one on the Mac, and the app goes to it.
Future<void> startStory(K0 k0, Story s, StoryStep x) => k0.tried(() async {
  final said = await k0.mac.ask(
    'POST',
    '/api/story/${s.id}/start',
    body: {'command': x.command},
    wait: const Duration(seconds: 60),
  );
  final session = said['story'] is Map ? (said['story'] as Map)['session_id'] as String? : null;
  await k0.look();
  if (session != null && k0.stories.any((s) => s.session == session)) k0.go(Place.session, session);
});
