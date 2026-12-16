// Keeps the pictures `walk_test.dart` takes: in the folder K0_SHOTS names, or in build/shots.
import 'dart:io';

import 'package:integration_test/integration_test_driver_extended.dart';

Future<void> main() => integrationDriver(
      onScreenshot: (name, bytes, [args]) async {
        final folder = Platform.environment['K0_SHOTS'] ?? 'build/shots';
        File('$folder/$name.png')
          ..createSync(recursive: true)
          ..writeAsBytesSync(bytes);
        return true;
      },
    );
