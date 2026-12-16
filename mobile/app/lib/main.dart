import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'net.dart';
import 'session.dart';

// The first trial: one live session on an iPhone, a tablet and in a browser, with what it takes to
// read it and answer it, and nothing drawn yet as the mockup has it.

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await loadCore();
  final mac = Mac();
  await mac.remember();
  runApp(MaterialApp(theme: ThemeData(fontFamily: 'Inter'), home: Trial(mac: mac)));
}

class Trial extends StatefulWidget {
  const Trial({super.key, required this.mac});
  final Mac mac;
  @override
  State<Trial> createState() => _TrialState();
}

class _TrialState extends State<Trial> {
  final address = TextEditingController(), code = TextEditingController(), words = TextEditingController();
  List<Map<String, dynamic>> stories = [];
  Session? session;
  String trouble = '';
  bool paired = false;

  @override
  void initState() {
    super.initState();
    address.text = widget.mac.address;
    if (widget.mac.known) unawaited(home());
  }

  Future<void> tried(Future<void> Function() what) async {
    try {
      await what();
      trouble = '';
    } on Exception catch (e) {
      trouble = '$e';
      if (e is Refused && e.code == 401) paired = false;
    }
    if (mounted) setState(() {});
  }

  Future<void> home() => tried(() async {
        final said = await widget.mac.ask('GET', '/api/home');
        paired = true;
        stories = (said['stories'] as List).cast<Map<String, dynamic>>().where((s) => s['session'] != null).toList();
      });

  Future<void> pair() async {
    final kind = kIsWeb ? 'web' : defaultTargetPlatform == TargetPlatform.iOS ? 'iphone' : 'android';
    await tried(() => widget.mac.pair(address.text.trim(), code.text, 'Trial $kind', kind));
    if (trouble.isEmpty) await home();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(
          title: Text(session == null ? 'k0 trial' : '${session!.id.substring(0, 8)} · ${session!.around['state'] ?? '…'}'),
          actions: [
            TextButton(
              onPressed: () {
                session?.dispose();
                setState(() => session = null);
                unawaited(home());
              },
              child: const Text('k0'),
            ),
          ],
        ),
        body: SafeArea(
          child: Column(children: [
            if (trouble.isNotEmpty) Padding(padding: const EdgeInsets.all(12), child: Text(trouble)),
            Expanded(child: !paired ? door() : session == null ? list() : talk(session!)),
          ]),
        ),
      );

  Widget door() => ListView(padding: const EdgeInsets.all(20), children: [
        if (!kIsWeb) TextField(controller: address, decoration: const InputDecoration(labelText: 'Address')),
        TextField(controller: code, decoration: const InputDecoration(labelText: 'Code')),
        const SizedBox(height: 16),
        FilledButton(onPressed: pair, child: const Text('Connect')),
      ]);

  Widget list() => ListView(children: [
        for (final s in stories)
          ListTile(
            title: Text('${s['key']} ${s['title']} · ${s['stand']}'),
            subtitle: Text('${s['wants']}'),
            onTap: () => setState(() {
              session = Session(widget.mac, s['session'] as String)..addListener(() => setState(() {}));
            }),
          ),
      ]);

  Widget talk(Session s) => ListenableBuilder(
        listenable: s,
        builder: (context, _) => Column(children: [
          if (!s.linked) const LinearProgressIndicator(),
          Expanded(
            child: ListView.builder(
              reverse: true,
              padding: const EdgeInsets.all(16),
              itemCount: s.items.length,
              itemBuilder: (context, n) => item(s, s.items[s.items.length - 1 - n]),
            ),
          ),
          Padding(
            padding: const EdgeInsets.all(12),
            child: Row(children: [
              Expanded(child: TextField(controller: words, minLines: 1, maxLines: 5)),
              const SizedBox(width: 8),
              FilledButton(
                onPressed: () => tried(() async {
                  await s.send({'op': 'say', 'text': words.text});
                  words.clear();
                }),
                child: const Text('Send'),
              ),
            ]),
          ),
        ]),
      );

  Widget item(Session s, Map<String, dynamic> i) {
    final Widget what = switch (i['kind']) {
      'you' => Align(alignment: Alignment.centerRight, child: SelectableText('${i['text']}')),
      'tool' => Text('${i['state'] == 'running' ? '…' : '·'} ${i['name']} ${i['about']}'),
      'ask' when i['answered'] != null => Text('✓ ${i['answered']}'),
      'ask' when i['ask'] == 'questions' => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          for (final q in (i['questions'] as List).cast<Map<String, dynamic>>()) ...[
            Text('${q['text']}', style: const TextStyle(fontWeight: FontWeight.w600)),
            for (final c in (q['choices'] as List).cast<Map<String, dynamic>>())
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: FilledButton.tonal(
                  onPressed: () => tried(() => s.send({
                        'op': 'answer',
                        'id': i['id'],
                        'answers': [
                          [q['text'], c['label']]
                        ],
                      })),
                  child: Text('${c['label']}'),
                ),
              ),
          ],
        ]),
      'ask' => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          SelectableText('${i['plan'] ?? i['detail']}'),
          FilledButton(
            onPressed: () => tried(() => s.send(i['ask'] == 'plan'
                ? {'op': 'approve_plan', 'id': i['id'], 'then': 'default'}
                : {'op': 'approve', 'id': i['id'], 'remember': false})),
            child: const Text('Go'),
          ),
        ]),
      _ => SelectableText('${i['text']}'),
    };
    return Padding(padding: const EdgeInsets.symmetric(vertical: 8), child: what);
  }
}
