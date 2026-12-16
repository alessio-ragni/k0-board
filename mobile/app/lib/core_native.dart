import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

final DynamicLibrary _lib = Platform.isAndroid ? DynamicLibrary.open('libk0_mobile_core.so') : DynamicLibrary.process();

final _open = _lib.lookupFunction<Pointer<Void> Function(), Pointer<Void> Function()>('k0_open');
final _close = _lib.lookupFunction<Void Function(Pointer<Void>), void Function(Pointer<Void>)>('k0_close');
final _room = _lib.lookupFunction<Pointer<Uint8> Function(Size), Pointer<Uint8> Function(int)>('k0_room');
final _call = _lib
    .lookupFunction<
      Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint8>, Size),
      Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint8>, int)
    >('k0_call');
final _free = _lib.lookupFunction<Void Function(Pointer<Uint8>), void Function(Pointer<Uint8>)>('k0_free');

/// Nothing to wait for here: the code is in the app.
Future<void> loadCore() async {}

class Core {
  Pointer<Void> _talk = _open();

  Map<String, dynamic> call(Map<String, dynamic> ask) {
    final said = utf8.encode(jsonEncode(ask));
    final room = _room(said.length);
    room.asTypedList(said.length).setAll(0, said);
    final answer = _call(_talk, room, said.length);
    final head = answer.asTypedList(4);
    final length = head[0] | head[1] << 8 | head[2] << 16 | head[3] << 24;
    final text = utf8.decode((answer + 4).asTypedList(length));
    _free(answer);
    return jsonDecode(text) as Map<String, dynamic>;
  }

  void close() {
    if (_talk != nullptr) _close(_talk);
    _talk = nullptr;
  }
}
