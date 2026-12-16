// ignore_for_file: non_constant_identifier_names
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

extension type _Memory(JSObject _) implements JSObject {
  external JSArrayBuffer get buffer;
}

extension type _Exports(JSObject _) implements JSObject {
  external _Memory get memory;
  external int k0_open();
  external void k0_close(int talk);
  external int k0_room(int length);
  external int k0_call(int talk, int ask, int length);
  external void k0_free(int said);
}

extension type _Instance(JSObject _) implements JSObject {
  external _Exports get exports;
}

extension type _Loaded(JSObject _) implements JSObject {
  external _Instance get instance;
}

@JS('WebAssembly.instantiate')
external JSPromise<_Loaded> _instantiate(JSArrayBuffer bytes, JSObject imports);

late final _Exports _core;

Future<void> loadCore() async {
  final answer = await web.window.fetch('k0_mobile_core.wasm'.toJS).toDart;
  if (!answer.ok) throw StateError('The page is missing a piece: k0_mobile_core.wasm');
  final loaded = await _instantiate(await answer.arrayBuffer().toDart, JSObject()).toDart;
  _core = loaded.instance.exports;
}

class Core {
  int _talk = _core.k0_open();

  /// Taken again every time: the memory moves when it grows.
  Uint8List _bytes(int at, int length) => _core.memory.buffer.toDart.asUint8List(at, length);

  Map<String, dynamic> call(Map<String, dynamic> ask) {
    final said = utf8.encode(jsonEncode(ask));
    final room = _core.k0_room(said.length);
    _bytes(room, said.length).setAll(0, said);
    final answer = _core.k0_call(_talk, room, said.length);
    final head = _bytes(answer, 4);
    final length = head[0] | head[1] << 8 | head[2] << 16 | head[3] << 24;
    final text = utf8.decode(_bytes(answer + 4, length));
    _core.k0_free(answer);
    return jsonDecode(text) as Map<String, dynamic>;
  }

  void close() {
    if (_talk != 0) _core.k0_close(_talk);
    _talk = 0;
  }
}
