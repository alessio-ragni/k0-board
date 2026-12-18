/// Where a recording is kept while the Mac has not written it down: a file on a phone, memory in a
/// browser, which has nowhere else to keep it.
library;

export 'sound_store_io.dart' if (dart.library.js_interop) 'sound_store_web.dart';
