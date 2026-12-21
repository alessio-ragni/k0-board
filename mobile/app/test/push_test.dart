import 'dart:async';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:k0_mobile/net.dart';
import 'package:k0_mobile/recording.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  FlutterSecureStorage.setMockInitialValues({});

  test('a send that fails says so at once, and the next one is free to go', () async {
    final mac = Mac()..address = 'http://127.0.0.1:1';
    final recordings = Recordings(mac);
    final r = recordings.begin('a-session');
    for (var n = 0; n < 2; n++) {
      Object? said;
      try {
        await recordings.push(r).timeout(const Duration(seconds: 20));
      } catch (e) {
        said = e;
      }
      expect(said, isNot(isA<TimeoutException>()), reason: 'a send never waits on itself');
      expect(said, isNotNull);
    }
    expect(recordings.waiting.single.id, r.id, reason: 'and the recording is still there');
  });
}
