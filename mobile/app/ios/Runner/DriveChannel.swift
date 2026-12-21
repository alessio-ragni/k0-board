// The app's driving mode on an iPhone: Flutter draws it (lib/drive.dart), and the same driver as
// CarPlay's speaks, listens and talks to the Mac.

import Flutter
import Speech

@MainActor final class DriveChannel: NSObject, FlutterStreamHandler {
  static var shared: DriveChannel?
  private var driver: CarDriver?
  private var out: FlutterEventSink?

  init(_ messenger: FlutterBinaryMessenger) {
    super.init()
    FlutterEventChannel(name: "k0/drive/screen", binaryMessenger: messenger).setStreamHandler(self)
    FlutterMethodChannel(name: "k0/drive", binaryMessenger: messenger).setMethodCallHandler { [weak self] call, done in
      let a = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      case "start": self?.start()
      case "stop": self?.stop()
      case "look": Task { await self?.driver?.look() }
      case "tap": self?.driver?.tap(a["action"] as? String ?? "", a["x"] as? String ?? "")
      default: return done(FlutterMethodNotImplemented)
      }
      done(nil)
    }
  }

  private func start() {
    guard driver == nil else { return }
    if CarScene.connected { return carCame() }
    SFSpeechRecognizer.requestAuthorization { _ in }
    let d = CarDriver(inCar: false)
    d.onScreen = { [weak self] in self?.out?(["screen": $0]) }
    d.onLevel = { [weak self] in self?.out?(["level": $0]) }
    driver = d
    d.start()
  }

  private func stop() {
    driver?.stop()
    driver = nil
  }

  /// The phone was plugged into a car: k0 speaks from there.
  func carCame() {
    stop()
    out?(["screen": ["kind": "car"]])
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    out = events
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    out = nil
    return nil
  }
}
