/// The part of a session shared with the window on the Mac (`mobile/core`, in Rust): what the relay
/// says goes in, what to draw comes out. On a phone it is linked in; in a browser it is WebAssembly.
library;

export 'core_native.dart' if (dart.library.js_interop) 'core_web.dart';
