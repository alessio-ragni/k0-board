import 'dart:typed_data';

class SoundStore {
  final Map<String, BytesBuilder> _kept = {};

  Future<void> add(String id, Uint8List sound) async => _kept.putIfAbsent(id, BytesBuilder.new).add(sound);

  Future<int> length(String id) async => _kept[id]?.length ?? 0;

  Future<Uint8List> read(String id, int from, int most) async {
    final all = _kept[id]?.toBytes() ?? Uint8List(0);
    return Uint8List.sublistView(all, from.clamp(0, all.length), (from + most).clamp(0, all.length));
  }

  Future<void> drop(String id) async => _kept.remove(id);
}
