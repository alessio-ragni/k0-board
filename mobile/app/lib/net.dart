import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:http/http.dart' as http;

/// What k0 said no to, in its own words.
class Refused implements Exception {
  Refused(this.code, this.why, [this.said = const {}]);
  final int code;
  final String why;

  /// The whole answer, for what it says beside the reason.
  final Map<String, dynamic> said;
  @override
  String toString() => why;
}

/// The Mac did not answer at all.
class Away implements Exception {
  @override
  String toString() => 'Your Mac isn’t answering';
}

/// k0 on the Mac, through the door it keeps for devices (`server/src/mobile.rs`).
class Mac {
  Mac({http.Client? client}) : _client = client ?? http.Client();

  final http.Client _client;
  // Readable once the phone has been unlocked after it was switched on: the car speaks to the Mac with
  // the phone locked in a pocket (docs/mobile/README.md, k0 Car).
  static const _kept = FlutterSecureStorage(iOptions: IOSOptions(accessibility: KeychainAccessibility.first_unlock));

  /// `https://your-mac.tailnet.ts.net`. In a browser, the page's own.
  String address = '';
  String _secret = '';

  Future<void> remember() async {
    if (kIsWeb) {
      address = Uri.base.origin;
      return;
    }
    address = await _kept.read(key: 'address') ?? '';
    _secret = await _kept.read(key: 'secret') ?? '';
    // Kept before the car was there, readable only while unlocked: written again, once, the new way.
    if (_secret.isNotEmpty && !await flag('locked-readable')) {
      for (final (key, value) in [('address', address), ('secret', _secret)]) {
        await _kept.delete(key: key);
        await _kept.write(key: key, value: value);
      }
      await setFlag('locked-readable', true);
    }
  }

  Future<void> forget() async {
    _secret = '';
    if (kIsWeb) return;
    for (final key in ['address', 'secret', 'home', 'drafts']) {
      await _kept.delete(key: key);
    }
  }

  /// How things last stood, for when the Mac does not answer. Kept where the key is; a page keeps nothing.
  Future<void> keep(String home) async {
    if (!kIsWeb) await _kept.write(key: 'home', value: home);
  }

  Future<String?> recall() async => kIsWeb ? null : _kept.read(key: 'home');

  /// Anything else kept on this device: what is being written, the recordings still to send.
  /// A page keeps them in memory alone.
  final Map<String, String> _page = {};
  Future<void> keepAs(String key, String value) async =>
      kIsWeb ? _page[key] = value : await _kept.write(key: 'keep-$key', value: value);
  Future<String?> recallAs(String key) async => kIsWeb ? _page[key] : _kept.read(key: 'keep-$key');

  /// The app's own switches, kept on this device: the screen always on.
  Future<bool> flag(String name) async => await _kept.read(key: 'flag-$name') == 'on';
  Future<void> setFlag(String name, bool on) => _kept.write(key: 'flag-$name', value: on ? 'on' : 'off');

  bool get known => kIsWeb || _secret.isNotEmpty;

  Map<String, String> get _headers => {
    'content-type': 'application/json',
    if (_secret.isNotEmpty) 'authorization': 'Bearer $_secret',
  };

  Future<Map<String, dynamic>> ask(
    String method,
    String path, {
    Object? body,
    List<int>? bytes,
    Duration wait = const Duration(seconds: 20),
  }) async {
    final request = http.Request(method, Uri.parse('$address$path'))..headers.addAll(_headers);
    if (bytes != null) {
      request.bodyBytes = bytes;
    } else if (body != null) {
      request.body = jsonEncode(body);
    }
    final http.Response answer;
    try {
      answer = await http.Response.fromStream(await _client.send(request).timeout(wait)).timeout(wait);
    } on Exception {
      throw Away();
    }
    Object? said;
    try {
      said = jsonDecode(utf8.decode(answer.bodyBytes));
    } on FormatException {
      said = null;
    }
    // Tailscale answers for a k0 that is closed.
    if (answer.statusCode == 502 && said == null) throw Away();
    final map = said is Map<String, dynamic> ? said : <String, dynamic>{};
    if (answer.statusCode >= 400) {
      throw Refused(answer.statusCode, map['error'] as String? ?? 'k0 could not do it (${answer.statusCode}).', map);
    }
    return map;
  }

  Future<void> pair(String where, String code, String name, String kind) async {
    if (!kIsWeb) address = where;
    final said = await ask('POST', '/api/pair', body: {'code': code, 'name': name, 'kind': kind});
    if (kIsWeb) return; // The browser keeps it in a cookie no page can read.
    _secret = said['secret'] as String;
    await _kept.write(key: 'address', value: address);
    await _kept.write(key: 'secret', value: _secret);
  }

  /// What happens in a session, from now until somebody stops listening or the Mac goes. k0 says it
  /// is there every 15 seconds: after 40 of silence it is taken for gone.
  Stream<Map<String, dynamic>> listen(String session) async* {
    final request = http.Request('GET', Uri.parse('$address/api/session/$session/stream'))..headers.addAll(_headers);
    final answer = await _client.send(request).timeout(const Duration(seconds: 20));
    if (answer.statusCode != 200) throw Refused(answer.statusCode, 'k0 does not let this device listen.');
    final lines = answer.stream
        .timeout(const Duration(seconds: 40))
        .transform(utf8.decoder)
        .transform(const LineSplitter());
    await for (final line in lines) {
      if (line.startsWith('data: ')) yield jsonDecode(line.substring(6)) as Map<String, dynamic>;
    }
  }
}
