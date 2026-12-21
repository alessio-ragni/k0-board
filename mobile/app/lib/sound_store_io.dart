import 'dart:io';
import 'dart:typed_data';

import 'package:path_provider/path_provider.dart';

class SoundStore {
  Directory? _dir;

  Future<File> _file(String id) async {
    _dir ??= Directory('${(await getApplicationSupportDirectory()).path}/voice')..createSync(recursive: true);
    return File('${_dir!.path}/$id.pcm');
  }

  Future<void> add(String id, Uint8List sound) async =>
      (await _file(id)).writeAsBytes(sound, mode: FileMode.append, flush: true);

  Future<int> length(String id) async {
    final f = await _file(id);
    return f.existsSync() ? f.lengthSync() : 0;
  }

  Future<Uint8List> read(String id, int from, int most) async {
    final f = await (await _file(id)).open();
    try {
      await f.setPosition(from);
      return await f.read(most);
    } finally {
      await f.close();
    }
  }

  Future<void> drop(String id) async {
    final f = await _file(id);
    if (f.existsSync()) f.deleteSync();
  }
}
