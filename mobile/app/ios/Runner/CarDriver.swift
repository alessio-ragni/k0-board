// k0 while driving, without a screen of its own: it asks the shared core what to do and does it.
//
// CarPlay (`CarScene`) and the app's driving mode (`DriveChannel`) both draw what this says and tell it
// what was pressed. What is said, what is on the screen and what goes to the Mac are decided in the
// core (mobile/core/src/car.rs), the same code the tests try. It works with the phone locked: the
// address and the key are read from the keychain, and it talks to the Mac by itself.

import Foundation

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

  func call(_ event: [String: Any]) -> [String: Any] { ask(["do": "car", "car": event]) }

  func ask(_ what: [String: Any]) -> [String: Any] {
    guard let data = try? JSONSerialization.data(withJSONObject: what) else { return [:] }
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
    if let sound = body as? Data {
      r.setValue("application/octet-stream", forHTTPHeaderField: "content-type")
      r.httpBody = sound
    } else if let body {
      r.httpBody = try? JSONSerialization.data(withJSONObject: body)
    }
    return r
  }

  /// `(status, body)`, or `nil` when the Mac did not answer at all.
  func ask(_ method: String, _ path: String, _ body: Any? = nil, wait: Double = 20) async -> (Int, [String: Any])? {
    var r = request(method, path, body)
    r.timeoutInterval = wait
    guard let (data, resp) = try? await session.data(for: r) else { return nil }
    let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    return ((resp as? HTTPURLResponse)?.statusCode ?? 0, json)
  }

  /// A session's events as they happen, until nobody listens or the Mac goes.
  func stream(_ sessionId: String) -> AsyncStream<[String: Any]> {
    var r = request("GET", "/api/session/\(sessionId)/stream")
    r.timeoutInterval = 60
    return AsyncStream { out in
      let task = Task {
        if let (bytes, _) = try? await session.bytes(for: r) {
          do {
            for try await line in bytes.lines where line.hasPrefix("data: ") {
              if let d = line.dropFirst(6).data(using: .utf8), let e = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] { out.yield(e) }
            }
          } catch {}
        }
        out.finish()
      }
      out.onTermination = { _ in task.cancel() }
    }
  }
}

// ── The driver ───────────────────────────────────────────────────────────────

@MainActor final class CarDriver {
  private let core = CarCore(), mac = CarMac()
  private var audio: CarAudio!
  private var looking: Task<Void, Never>?
  private var followed: [String: Task<Void, Never>] = [:]
  private var stamp = "", lang = "en"
  private var going = false
  var onScreen: (([String: Any]) -> Void)?
  var onLevel: ((Double) -> Void)?

  init(inCar: Bool) {
    audio = CarAudio(inCar: inCar, mac: mac, core: core) { [weak self] what in
      Task { @MainActor in _ = await self?.mac.ask("POST", "/api/log", ["what": what]) }
    }
    audio.onHeard = { [weak self] h in self?.tell(["heard": h.text, "lang": h.lang, "over": h.over]) }
    audio.onInterrupt = { [weak self] in self?.tell(["interrupt": true]) }
    audio.onDeaf = { [weak self] why in self?.tell(["deaf": why]) }
    audio.onLevel = { [weak self] l in self?.onLevel?(l) }
  }

  func start() {
    guard !going else { return }
    going = true
    tell(["lang": String((Locale.preferredLanguages.first ?? "en").prefix(2))])
    guard mac.remember() else { return tell(["away": true]) }
    Task { _ = await mac.ask("POST", "/api/drive", [:] as [String: Any]) }
    // The first screen every three seconds, while somebody drives and never otherwise.
    looking = Task { [weak self] in
      while !Task.isCancelled {
        await self?.look()
        try? await Task.sleep(nanoseconds: 3_000_000_000)
      }
    }
  }

  func stop() {
    guard going else { return }
    going = false
    looking?.cancel()
    followed.values.forEach { $0.cancel() }
    followed = [:]
    audio.release()
    Task { _ = await mac.ask("DELETE", "/api/drive") }
  }

  func tap(_ action: String, _ x: String) {
    audio.hush()
    tell(["tap": action, "x": x])
  }

  func look() async {
    guard going else { return }
    let since = stamp.isEmpty ? "" : "&since=\(stamp)"
    guard let (status, home) = await mac.ask("GET", "/api/home?car=\(lang)\(since)"), status == 200 else {
      stamp = ""
      return tell(["away": true])
    }
    stamp = home["stamp"] as? String ?? stamp
    tell(["home": home])
  }

  /// One event to the core, and everything it says to do.
  private func tell(_ event: [String: Any]) {
    let out = core.call(event)
    lang = out["lang"] as? String ?? lang
    if let screen = out["screen"] as? [String: Any] { onScreen?(screen) }
    let mode = (out["screen"] as? [String: Any])?["mode"] as? String, news = event["home"] != nil || event["event"] != nil || event["history"] != nil
    if let say = out["say"] as? String {
      audio.speak(say, lang: lang, over: out["over"] as? Bool ?? false) { [weak self] in self?.tell(["spoken": true]) }
    } else if news {
      // Nothing about the voice has changed.
    } else if out["listen"] as? Bool == true {
      audio.listen(lang: lang)
    } else if mode == nil {
      audio.release()
    }
    for r in out["send"] as? [[String: Any]] ?? [] { carry(r) }
    if let follow = out["follow"] as? [String] { self.follow(Set(follow)) }
  }

  private func carry(_ r: [String: Any]) {
    Task {
      let said = await mac.ask(r["method"] as? String ?? "POST", r["path"] as? String ?? "/", r["body"], wait: r["wait"] as? Double ?? 40)
      let ok = said.map { (200..<300).contains($0.0) } ?? false
      let why = said?.1["error"] as? String ?? (said == nil ? (lang == "it" ? "il Mac non risponde." : "the Mac isn't answering.") : "")
      tell(["done": ["tag": r["tag"] ?? "", "ok": ok, "why": why, "body": said?.1 ?? [:]] as [String: Any]])
    }
  }

  /// Who is blocked is followed live: its past once, then what happens, as the phone does.
  private func follow(_ now: Set<String>) {
    for (s, t) in followed where !now.contains(s) {
      t.cancel()
      followed[s] = nil
    }
    for s in now where followed[s] == nil && going {
      followed[s] = Task { [weak self] in
        guard let mac = self?.mac else { return }
        // What arrives while the past is being read waits here, and comes after it.
        var waiting: [[String: Any]]? = []
        for await e in mac.stream(s) {
          guard let self, !Task.isCancelled else { return }
          if e["k0"] as? String == "hello" {
            Task {
              if let (status, past) = await mac.ask("GET", "/api/session/\(s)/history"), status == 200 {
                self.tell(["history": ["session": s, "lines": past["lines"] ?? [], "cwd": past["cwd"] ?? ""] as [String: Any]])
              }
              for late in waiting ?? [] { self.tell(["event": ["session": s, "event": late] as [String: Any]]) }
              waiting = nil
            }
          } else if waiting != nil {
            waiting?.append(e)
          } else {
            self.tell(["event": ["session": s, "event": e] as [String: Any]])
          }
        }
        // The stream ended by itself: it is opened again at the next look.
        if !Task.isCancelled { self?.followed[s] = nil }
      }
    }
  }
}
