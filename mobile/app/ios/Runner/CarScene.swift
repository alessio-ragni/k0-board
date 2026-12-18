// k0 Car: k0 on the car's screen, through CarPlay.
//
// What is said, what is on the screen and what goes to the Mac are decided in the shared core
// (mobile/core/src/car.rs), the same code the tests try. Here only what iOS has to do: draw the
// templates it was told to, speak, listen, and carry requests to the Mac. It runs with the phone
// locked and without the Flutter app on screen, so it reads the key the app keeps in the keychain
// and talks to the Mac by itself.

import AVFoundation
import CarPlay
import Speech
import UIKit

// ── The shared core ──────────────────────────────────────────────────────────

@_silgen_name("k0_open") private func k0_open() -> UnsafeMutableRawPointer?
@_silgen_name("k0_room") private func k0_room(_ len: Int) -> UnsafeMutablePointer<UInt8>?
@_silgen_name("k0_call") private func k0_call(_ talk: UnsafeMutableRawPointer?, _ ask: UnsafeMutablePointer<UInt8>?, _ len: Int) -> UnsafeMutablePointer<UInt8>?
@_silgen_name("k0_free") private func k0_free(_ said: UnsafeMutablePointer<UInt8>?)
@_silgen_name("k0_close") private func k0_close(_ talk: UnsafeMutableRawPointer?)

/// The car's part of the shared core: one event in, the whole car out.
final class CarCore {
  private let talk = k0_open()
  deinit { k0_close(talk) }

  func call(_ event: [String: Any]) -> [String: Any] {
    guard let data = try? JSONSerialization.data(withJSONObject: ["do": "car", "car": event]) else { return [:] }
    let room = k0_room(data.count)
    data.withUnsafeBytes { room?.update(from: $0.bindMemory(to: UInt8.self).baseAddress!, count: data.count) }
    guard let said = k0_call(talk, room, data.count) else { return [:] }
    let len = Int(said[0]) | Int(said[1]) << 8 | Int(said[2]) << 16 | Int(said[3]) << 24
    let out = Data(bytes: said + 4, count: len)
    k0_free(said)
    return (try? JSONSerialization.jsonObject(with: out)) as? [String: Any] ?? [:]
  }
}

// ── The Mac ──────────────────────────────────────────────────────────────────

/// k0 on the Mac, through the door it keeps for devices, with the key the app was given.
final class CarMac {
  private(set) var address = ""
  private var secret = ""
  private let session: URLSession = {
    let c = URLSessionConfiguration.default
    c.timeoutIntervalForRequest = 20
    return URLSession(configuration: c)
  }()

  /// What the app wrote with flutter_secure_storage: readable once the phone was unlocked after it was switched on.
  func remember() -> Bool {
    func kept(_ key: String) -> String {
      let q: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "flutter_secure_storage_service",
                                kSecAttrAccount: key, kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]
      var out: CFTypeRef?
      guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return "" }
      return String(data: d, encoding: .utf8) ?? ""
    }
    address = kept("address")
    secret = kept("secret")
    return !address.isEmpty && !secret.isEmpty
  }

  private func request(_ method: String, _ path: String, _ body: Any? = nil) -> URLRequest {
    var r = URLRequest(url: URL(string: address + path)!)
    r.httpMethod = method
    r.setValue("Bearer \(secret)", forHTTPHeaderField: "authorization")
    r.setValue("application/json", forHTTPHeaderField: "content-type")
    if let body { r.httpBody = try? JSONSerialization.data(withJSONObject: body) }
    return r
  }

  /// `(status, body)`, or `nil` when the Mac did not answer at all.
  func ask(_ method: String, _ path: String, _ body: Any? = nil) async -> (Int, [String: Any])? {
    guard let (data, resp) = try? await session.data(for: request(method, path, body)) else { return nil }
    let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    return ((resp as? HTTPURLResponse)?.statusCode ?? 0, json)
  }

  /// A session's events as they happen, until the task is cancelled or the Mac goes.
  func stream(_ sessionId: String, _ each: @escaping ([String: Any]) -> Void) async {
    var r = request("GET", "/api/session/\(sessionId)/stream")
    r.timeoutInterval = 60
    guard let (bytes, _) = try? await session.bytes(for: r) else { return }
    do {
      for try await line in bytes.lines where line.hasPrefix("data: ") {
        if let d = line.dropFirst(6).data(using: .utf8), let e = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] {
          each(e)
        }
      }
    } catch {}
  }
}

// ── Speaking and listening ───────────────────────────────────────────────────

/// The voice, behind one door, so that it can be replaced without touching the rest (D4).
protocol CarVoice: AnyObject {
  func speak(_ text: String, lang: String, done: @escaping () -> Void)
  func listen(lang: String, heard: @escaping (String) -> Void)
  func hush()
}

/// The iPhone's own: free, on the phone, and the best voice installed for the language.
final class PhoneVoice: NSObject, CarVoice, AVSpeechSynthesizerDelegate {
  private let synth = AVSpeechSynthesizer()
  private var spoken: (() -> Void)?
  private let engine = AVAudioEngine()
  private var task: SFSpeechRecognitionTask?
  private var silence: Timer?
  private var heard: ((String) -> Void)?

  override init() {
    super.init()
    synth.delegate = self
  }

  /// The audio is held only while k0 speaks or listens: the music comes back after.
  private func hold(_ on: Bool) {
    let s = AVAudioSession.sharedInstance()
    if on {
      try? s.setCategory(.playAndRecord, mode: .spokenAudio, options: [.duckOthers, .allowBluetoothHFP, .defaultToSpeaker])
      try? s.setActive(true)
    } else {
      try? s.setActive(false, options: .notifyOthersOnDeactivation)
    }
  }

  func speak(_ text: String, lang: String, done: @escaping () -> Void) {
    hush()
    hold(true)
    spoken = done
    let u = AVSpeechUtterance(string: text)
    let all = AVSpeechSynthesisVoice.speechVoices().filter { $0.language.hasPrefix(String(lang.prefix(2))) }
    u.voice = all.max { $0.quality.rawValue < $1.quality.rawValue } ?? AVSpeechSynthesisVoice(language: lang)
    synth.speak(u)
  }

  func speechSynthesizer(_ s: AVSpeechSynthesizer, didFinish u: AVSpeechUtterance) {
    let done = spoken
    spoken = nil
    done?()
  }

  func listen(lang: String, heard: @escaping (String) -> Void) {
    hush()
    self.heard = heard
    guard let recognizer = SFSpeechRecognizer(locale: Locale(identifier: lang)), recognizer.isAvailable else { return finish("") }
    hold(true)
    let request = SFSpeechAudioBufferRecognitionRequest()
    request.shouldReportPartialResults = true
    if recognizer.supportsOnDeviceRecognition { request.requiresOnDeviceRecognition = true }
    let input = engine.inputNode
    input.installTap(onBus: 0, bufferSize: 1024, format: input.outputFormat(forBus: 0)) { b, _ in request.append(b) }
    engine.prepare()
    guard (try? engine.start()) != nil else { return finish("") }
    var last = ""
    // Nothing said in eight seconds is nothing; a pause of a second and a half after words is the end.
    silence = Timer.scheduledTimer(withTimeInterval: 8, repeats: false) { [weak self] _ in self?.finish(last) }
    task = recognizer.recognitionTask(with: request) { [weak self] result, error in
      DispatchQueue.main.async {
        guard let self else { return }
        if let result {
          last = result.bestTranscription.formattedString
          if result.isFinal { return self.finish(last) }
          self.silence?.invalidate()
          self.silence = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: false) { [weak self] _ in self?.finish(last) }
        } else if error != nil {
          self.finish(last)
        }
      }
    }
  }

  private func finish(_ text: String) {
    let h = heard
    heard = nil
    stopListening()
    hold(false)
    h?(text)
  }

  private func stopListening() {
    silence?.invalidate()
    silence = nil
    task?.cancel()
    task = nil
    if engine.isRunning {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
    }
  }

  func hush() {
    spoken = nil
    heard = nil
    if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
    stopListening()
  }
}

// ── The screens ──────────────────────────────────────────────────────────────

private extension UIColor {
  convenience init(_ hex: UInt32) {
    self.init(red: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
  }
}

/// The colours of k0's states (docs/mockup/k0.js), flat and solid (D33).
private func tint(_ name: String, dark: Bool) -> UIColor {
  switch name {
  case "approve": return UIColor(0xFDD0A2)
  case "ask": return UIColor(0xFBB4B4)
  case "stopped": return UIColor(0xF47C7C)
  case "turn": return UIColor(0xFDE68A)
  default: return dark ? UIColor(0x4A4A51) : UIColor(0xC4C4CB)
  }
}

/// One picture for the light car and one for the dark, chosen by iOS (D34).
private func both(_ draw: (Bool) -> UIImage) -> UIImage {
  let light = draw(false), dark = draw(true)
  let asset = UIImageAsset()
  asset.register(light, with: UITraitCollection(userInterfaceStyle: .light))
  asset.register(dark, with: UITraitCollection(userInterfaceStyle: .dark))
  return asset.image(with: .current)
}

private func round(_ symbol: String, tint name: String) -> UIImage {
  both { dark in
    UIGraphicsImageRenderer(size: CGSize(width: 96, height: 96)).image { _ in
      tint(name, dark: dark).setFill()
      UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: 96, height: 96)).fill()
      let ink: UIColor = name == "grey" && dark ? .white : UIColor(0x1D1D1F)
      let s = UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 40, weight: .semibold))?.withTintColor(ink, renderingMode: .alwaysOriginal)
      s?.draw(in: CGRect(x: 48 - (s?.size.width ?? 0) / 2, y: 48 - (s?.size.height ?? 0) / 2, width: s?.size.width ?? 0, height: s?.size.height ?? 0))
    }
  }
}

private func dot(_ name: String) -> UIImage {
  both { dark in
    UIGraphicsImageRenderer(size: CGSize(width: 24, height: 24)).image { _ in
      tint(name, dark: dark).setFill()
      UIBezierPath(ovalIn: CGRect(x: 2, y: 2, width: 20, height: 20)).fill()
    }
  }
}

/// A sound wave that moves, with nothing around it, so that it is never taken for a button (D32).
private func wave(listening: Bool) -> UIImage {
  let ink = listening ? UIColor(0x4C8DF0) : UIColor(0xEC8E6D)
  let frames = (0..<8).map { f -> UIImage in
    UIGraphicsImageRenderer(size: CGSize(width: 150, height: 120)).image { _ in
      ink.setFill()
      for i in 0..<5 {
        let phase: Double = Double(f) * Double.pi / 8 + Double(i) * 0.9
        let h: Double = 24 + 80 * abs(sin(phase))
        let x: Double = 15 + Double(i) * 26
        UIBezierPath(roundedRect: CGRect(x: x, y: 60 - h / 2, width: 14, height: h), cornerRadius: 7).fill()
      }
    }
  }
  return UIImage.animatedImage(with: frames, duration: 0.9) ?? frames[0]
}

// ── The scene ────────────────────────────────────────────────────────────────

@objc(CarScene)
final class CarScene: UIResponder, CPTemplateApplicationSceneDelegate {
  private var ui: CPInterfaceController?
  private let core = CarCore()
  private let mac = CarMac()
  private let voice: CarVoice = PhoneVoice()
  private var stamp = ""
  private var looking: Task<Void, Never>?
  private var followed: [String: Task<Void, Never>] = [:]
  private var shown: NSDictionary?
  private var alert = false
  private let lang = Locale.preferredLanguages.first ?? "en"

  func templateApplicationScene(_ scene: CPTemplateApplicationScene, didConnect controller: CPInterfaceController) {
    ui = controller
    SFSpeechRecognizer.requestAuthorization { _ in }
    apply(core.call(["lang": lang]))
    guard mac.remember() else { return apply(core.call(["away": true])) }
    // The first screen every three seconds, while the car is connected and nowhere else.
    looking = Task { @MainActor [weak self] in
      while !Task.isCancelled {
        await self?.look()
        try? await Task.sleep(nanoseconds: 3_000_000_000)
      }
    }
  }

  func templateApplicationScene(_ scene: CPTemplateApplicationScene, didDisconnectInterfaceController controller: CPInterfaceController) {
    looking?.cancel()
    followed.values.forEach { $0.cancel() }
    followed = [:]
    voice.hush()
    ui = nil
  }

  @MainActor private func look() async {
    let code = String(lang.prefix(2))
    guard let (status, home) = await mac.ask("GET", "/api/home?car=\(code)" + (stamp.isEmpty ? "" : "&since=\(stamp)")), status == 200 else {
      return apply(core.call(["away": true]))
    }
    stamp = home["stamp"] as? String ?? stamp
    apply(core.call(["home": home]))
  }

  /// Everything the core said to do.
  @MainActor private func apply(_ out: [String: Any]) {
    if let screen = out["screen"] as? [String: Any] { draw(screen) }
    if let say = out["say"] as? String {
      voice.speak(say, lang: lang) { [weak self] in DispatchQueue.main.async { self?.apply(self?.core.call(["spoken": true]) ?? [:]) } }
    } else if out["listen"] as? Bool == true {
      voice.listen(lang: lang) { [weak self] h in DispatchQueue.main.async { self?.apply(self?.core.call(["heard": h]) ?? [:]) } }
    }
    for r in out["send"] as? [[String: Any]] ?? [] { carry(r) }
    if let follow = out["follow"] as? [String] { self.follow(Set(follow)) }
  }

  private func carry(_ r: [String: Any]) {
    Task { @MainActor in
      let said = await mac.ask(r["method"] as? String ?? "POST", r["path"] as? String ?? "/", r["body"])
      let ok = said.map { (200..<300).contains($0.0) } ?? false
      let why = said?.1["error"] as? String ?? (said == nil ? "the Mac isn't answering." : "")
      apply(core.call(["done": ["tag": r["tag"] ?? "", "ok": ok, "why": why, "body": said?.1 ?? [:]]]))
    }
  }

  /// Who is blocked is followed live: its past once, then what happens, as the phone does.
  private func follow(_ now: Set<String>) {
    for (s, t) in followed where !now.contains(s) {
      t.cancel()
      followed[s] = nil
    }
    for s in now where followed[s] == nil {
      followed[s] = Task { @MainActor [weak self] in
        guard let self else { return }
        var waiting: [[String: Any]]? = []
        await mac.stream(s) { [weak self] e in
          Task { @MainActor in
            guard let self else { return }
            if e["k0"] as? String == "hello" {
              if let (_, past) = await self.mac.ask("GET", "/api/session/\(s)/history") {
                self.apply(self.core.call(["history": ["session": s, "lines": past["lines"] ?? [], "cwd": past["cwd"] ?? ""]]))
              }
              for late in waiting ?? [] { self.apply(self.core.call(["event": ["session": s, "event": late]])) }
              waiting = nil
            } else if waiting != nil {
              waiting?.append(e)
            } else {
              self.apply(self.core.call(["event": ["session": s, "event": e]]))
            }
          }
        }
        followed[s] = nil
      }
    }
  }

  // Drawn only when it changed: CarPlay limits how often a screen may change.
  @MainActor private func draw(_ screen: [String: Any]) {
    guard let ui, NSDictionary(dictionary: screen) != shown else { return }
    shown = NSDictionary(dictionary: screen)
    let kind = screen["kind"] as? String ?? "home"
    if kind == "away" {
      if !alert {
        alert = true
        let a = CPAlertTemplate(titleVariants: [screen["title"] as? String ?? ""], actions: [
          CPAlertAction(title: lang.hasPrefix("it") ? "Riprova" : "Try again", style: .default) { [weak self] _ in
            Task { @MainActor in self?.alert = false; ui.dismissTemplate(animated: true, completion: nil); await self?.look() }
          },
        ])
        ui.presentTemplate(a, animated: true, completion: nil)
      }
      return
    }
    if alert {
      alert = false
      ui.dismissTemplate(animated: false, completion: nil)
    }
    let template: CPTemplate
    switch kind {
    case "list", "choices":
      let rows = (screen["rows"] as? [[String: Any]] ?? []).map { r -> CPListItem in
        let n = r["number"] as? Int
        let item = CPListItem(text: (n.map { "\($0). " } ?? "") + (r["title"] as? String ?? ""), detailText: r["detail"] as? String,
                              image: r["tint"].map { dot($0 as? String ?? "") } ?? (r["mic"] != nil ? UIImage(systemName: "mic") : nil))
        if r["on"] as? Bool == true { item.accessoryType = .none; item.setImage(UIImage(systemName: "checkmark.circle.fill")) }
        item.handler = { [weak self] _, done in
          Task { @MainActor in self?.tap(r) }
          done()
        }
        return item
      }
      let list = CPListTemplate(title: screen["title"] as? String, sections: [CPListSection(items: rows)])
      list.emptyViewTitleVariants = [screen["empty"] as? String ?? ""]
      template = list
    case "voice":
      template = voiceTemplate(screen)
    default:
      let cells = (screen["cells"] as? [[String: Any]] ?? []).map { c -> CPGridButton in
        let badge = (c["badge"] as? Int).flatMap { $0 > 0 ? " · \($0)" : nil } ?? ""
        let symbol = ["approve": "checkmark.shield", "ask": "questionmark.bubble", "turn": "flag"][c["tint"] as? String ?? ""] ?? "plus"
        return CPGridButton(titleVariants: [(c["label"] as? String ?? "") + badge], image: round(symbol, tint: c["tint"] as? String ?? "grey")) { [weak self] _ in
          Task { @MainActor in self?.tap(c) }
        }
      }
      template = CPGridTemplate(title: screen["title"] as? String, gridButtons: cells)
    }
    if let provider = template as? CPBarButtonProviding {
      provider.leadingNavigationBarButtons = bar(screen["left"])
      provider.trailingNavigationBarButtons = bar(screen["right"]) + (kind == "voice" ? fallbackButtons(screen) : [])
    }
    ui.setRootTemplate(template, animated: false, completion: nil)
  }

  private func bar(_ b: Any?) -> [CPBarButton] {
    guard let b = b as? [String: Any], let label = b["label"] as? String else { return [] }
    let on = b["on"] as? Bool == true
    let button = CPBarButton(title: on ? "● " + label : label) { [weak self] _ in Task { @MainActor in self?.tap(b) } }
    button.isEnabled = b["off"] as? Bool != true
    return [button]
  }

  @MainActor private func tap(_ b: [String: Any]) {
    voice.hush()
    apply(core.call(["tap": b["action"] ?? "", "x": b["x"] ?? ""]))
  }

  private func voiceTemplate(_ screen: [String: Any]) -> CPVoiceControlTemplate {
    let listening = screen["mode"] as? String == "listening"
    let state = CPVoiceControlState(identifier: listening ? "listening" : "speaking", titleVariants: [screen["title"] as? String ?? ""],
                                    image: wave(listening: listening), repeats: true)
    #if compiler(>=6.3)
    // iOS 26.4: the two big buttons under the wave (Yes and No, Show choices and Later, Stop).
    if #available(iOS 26.4, *) {
      state.actionButtons = (screen["buttons"] as? [[String: Any]] ?? []).prefix(2).map { b in
        CPButton(image: UIImage(systemName: Self.symbol(b["action"] as? String)) ?? UIImage()) { [weak self] _ in Task { @MainActor in self?.tap(b) } }
      }
    }
    #endif
    return CPVoiceControlTemplate(voiceControlStates: [state])
  }

  /// With an Xcode older than iOS 26.4 the two buttons go to the bar, so that a yes can still be pressed.
  private func fallbackButtons(_ screen: [String: Any]) -> [CPBarButton] {
    #if compiler(>=6.3)
    if #available(iOS 26.4, *) { return [] }
    #endif
    return (screen["buttons"] as? [[String: Any]] ?? []).prefix(2).map { b in
      CPBarButton(title: b["label"] as? String ?? "") { [weak self] _ in Task { @MainActor in self?.tap(b) } }
    }
  }

  private static func symbol(_ action: String?) -> String {
    ["yes": "checkmark", "no": "xmark", "later": "clock", "stop": "stop.fill", "choices": "list.number"][action ?? ""] ?? "circle"
  }
}
