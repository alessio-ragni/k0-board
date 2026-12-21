// The voice of k0 while driving, in CarPlay and in the app's driving mode alike: what is tried at a
// desk is what is heard in the car.
//
// One audio engine speaks and listens, so that the phone can take k0's own voice out of what the
// microphone hears, and k0 can be spoken over. The voice is the iPhone's own, free, and is behind
// `CarVoice` so that another can take its place. What is said is written down by Whisper on the Mac;
// the phone's own recognition is only there to catch a yes, a no, a stop or a number at once.

import AVFoundation
import Speech

protocol CarVoice: AnyObject {
  func speak(_ text: String, lang: String, done: @escaping () -> Void)
  func hush()
}

/// What the driver of the car is told by the sound.
struct Heard {
  var text: String
  var lang: String
  /// It was said while k0 was speaking.
  var over: Bool
}

final class CarAudio: NSObject, CarVoice {
  private let engine = AVAudioEngine()
  private let player = AVAudioPlayerNode()
  private let synth = AVSpeechSynthesizer()
  /// In the car's own screen, and not the phone's: the sound goes where the car says.
  let inCar: Bool
  private let mac: CarMac
  private let ear: CarCore
  private let log: (String) -> Void

  var onInterrupt: (() -> Void)?
  var onHeard: ((Heard) -> Void)?
  var onDeaf: (() -> Void)?
  /// How loud it is now, 0 to 1, for the wave.
  var onLevel: ((Double) -> Void)?

  private enum Doing { case nothing, speaking, listening, writing }
  private var doing = Doing.nothing
  private var canSpeakOver = false
  private var expected = "en"
  private var turn = 0
  private var pending = 0, written = false
  private var spoken: (() -> Void)?
  private var playerRate = 0.0

  // What is being said: the half second before it began too, or its first word is lost.
  private var before = Data()
  private var take: Take?
  private var over = false
  private var toSixteen: AVAudioConverter?
  private static let sixteen = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true)!

  private var words: SFSpeechAudioBufferRecognitionRequest?
  private var wordsTask: SFSpeechRecognitionTask?
  private var sure: DispatchWorkItem?

  init(inCar: Bool, mac: CarMac, core: CarCore, log: @escaping (String) -> Void) {
    self.inCar = inCar
    self.mac = mac
    self.ear = core
    self.log = log
    super.init()
    engine.attach(player)
    let n = NotificationCenter.default
    n.addObserver(self, selector: #selector(reconfigured), name: .AVAudioEngineConfigurationChange, object: engine)
    n.addObserver(self, selector: #selector(interrupted(_:)), name: AVAudioSession.interruptionNotification, object: nil)
  }

  deinit { NotificationCenter.default.removeObserver(self) }

  // ── The audio, held only while it is used ──────────────────────────────────

  private func hold() -> Bool {
    if engine.isRunning { return true }
    let s = AVAudioSession.sharedInstance()
    do {
      // Not `.spokenAudio`: with recording iOS refuses it, and what is left obeys the silent switch.
      // The speaker is asked for only outside the car, where the voice would go to the earpiece.
      try s.setCategory(.playAndRecord, mode: .voiceChat, options: inCar ? [.allowBluetoothHFP] : [.allowBluetoothHFP, .defaultToSpeaker])
      try s.setActive(true)
    } catch {
      log("audio: the session was refused: \(error.localizedDescription)")
      return false
    }
    // k0's own voice is taken out of what is heard. Without it, only a touch interrupts.
    var clean = true
    do {
      if !engine.inputNode.isVoiceProcessingEnabled { try engine.inputNode.setVoiceProcessingEnabled(true) }
    } catch {
      clean = false
      log("audio: no echo cancelling: \(error.localizedDescription)")
    }
    cancelsEcho = clean
    let input = engine.inputNode, format = input.outputFormat(forBus: 0)
    guard format.sampleRate > 0, format.channelCount > 0 else {
      log("audio: there is no microphone here")
      return false
    }
    toSixteen = AVAudioConverter(from: format, to: Self.sixteen)
    toSixteen?.channelMap = [0]
    input.removeTap(onBus: 0)
    input.installTap(onBus: 0, bufferSize: 2048, format: format) { [weak self] b, _ in self?.sound(b) }
    if playerRate == 0 { connect(22050) }
    engine.prepare()
    do { try engine.start() } catch {
      log("audio: the engine did not start: \(error.localizedDescription)")
      return false
    }
    let out = s.currentRoute.outputs.map { "\($0.portType.rawValue)" }.joined(separator: ","), from = s.currentRoute.inputs.map { "\($0.portType.rawValue)" }.joined(separator: ",")
    log("audio: out \(out), in \(from), volume \(Int(s.outputVolume * 100))%, echo cancelling \(clean ? "on" : "off")\(inCar ? ", in the car" : "")")
    return true
  }
  private var cancelsEcho = false

  /// The music comes back.
  func release() {
    hush()
    guard engine.isRunning else { return }
    engine.inputNode.removeTap(onBus: 0)
    engine.stop()
    try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
  }

  private func connect(_ rate: Double) {
    engine.connect(player, to: engine.mainMixerNode, format: AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1))
    playerRate = rate
  }

  /// The car was plugged in or out: the engine stopped by itself, and what was being said is said on.
  @objc private func reconfigured() {
    DispatchQueue.main.async { [self] in
      guard doing != .nothing, !engine.isRunning else { return }
      let was = doing, done = spoken
      if !hold() { return }
      if was == .speaking { done?() }
    }
  }

  /// A phone call: k0 is quiet, and has nothing more to say until it is asked.
  @objc private func interrupted(_ n: Notification) {
    guard let raw = n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt, AVAudioSession.InterruptionType(rawValue: raw) == .began else { return }
    DispatchQueue.main.async { [self] in
      guard doing != .nothing else { return }
      release()
      onHeard?(Heard(text: "", lang: "", over: false))
    }
  }

  // ── Speaking ───────────────────────────────────────────────────────────────

  static func voice(_ lang: String) -> AVSpeechSynthesisVoice? {
    let home = lang == "it" ? "it-IT" : "en-US"
    // The best one there is, and none of the funny ones; at the same quality, the language's own country.
    return AVSpeechSynthesisVoice.speechVoices().filter {
      if #available(iOS 17.0, *), $0.voiceTraits.contains(.isNoveltyVoice) { return false }
      return $0.language.hasPrefix(lang) && !$0.identifier.contains("eloquence")
    }
      .max { ($0.quality.rawValue, $0.language == home ? 1 : 0) < ($1.quality.rawValue, $1.language == home ? 1 : 0) } ?? AVSpeechSynthesisVoice(language: home)
  }

  func speak(_ text: String, lang: String, done: @escaping () -> Void) { speak(text, lang: lang, over: false, done: done) }

  /// `over`: whether somebody may speak over it.
  func speak(_ text: String, lang: String, over: Bool, done: @escaping () -> Void) {
    hush()
    guard hold() else { return done() }
    doing = .speaking
    canSpeakOver = over && cancelsEcho
    expected = lang
    _ = ear.ask(["do": "ear", "ear": ["reset": true]])
    turn += 1
    let mine = turn
    pending = 0
    written = false
    spoken = done
    if canSpeakOver { listenForWords(lang) }
    let u = AVSpeechUtterance(string: text)
    u.voice = Self.voice(lang)
    var said = false
    synth.write(u) { [weak self] b in
      guard let self, let b = b as? AVAudioPCMBuffer else { return }
      DispatchQueue.main.async {
        guard mine == self.turn else { return }
        if b.frameLength == 0 {
          self.written = true
          if !said { self.log("audio: the voice for \(lang) said nothing") }
          return self.finished(mine)
        }
        said = true
        self.play(b, mine)
      }
    }
  }

  private func play(_ b: AVAudioPCMBuffer, _ mine: Int) {
    if b.format.sampleRate != playerRate { connect(b.format.sampleRate) }
    let mono = AVAudioFormat(standardFormatWithSampleRate: b.format.sampleRate, channels: 1)!
    var out = b
    if b.format != mono {
      guard let c = AVAudioConverter(from: b.format, to: mono), let to = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: b.frameLength), (try? c.convert(to: to, from: b)) != nil else { return }
      out = to
    }
    pending += 1
    player.scheduleBuffer(out, completionCallbackType: .dataPlayedBack) { [weak self] _ in
      DispatchQueue.main.async {
        guard let self, mine == self.turn else { return }
        self.pending -= 1
        self.finished(mine)
      }
    }
    if !player.isPlaying { player.play() }
  }

  private func finished(_ mine: Int) {
    guard mine == turn, written, pending == 0, let done = spoken else { return }
    spoken = nil
    doing = .nothing
    done()
  }

  func hush() {
    turn += 1
    spoken = nil
    doing = .nothing
    synth.stopSpeaking(at: .immediate)
    if engine.isRunning { player.stop() }
    noWords()
    take?.drop()
    take = nil
  }

  // ── Listening ──────────────────────────────────────────────────────────────

  /// Until something was said, or nothing for nine seconds. `lang` is the one a single word is
  /// expected in. A phrase already begun over k0 goes on.
  func listen(lang: String) {
    expected = lang
    // Asked again while it already listens, or while what was said is being written down: it goes on.
    if doing == .listening || doing == .writing { return }
    guard hold() else { onDeaf?(); return }
    turn += 1
    doing = .listening
    over = false
    _ = ear.ask(["do": "ear", "ear": ["reset": true]])
    listenForWords(lang)
  }

  /// k0 stops speaking for whoever speaks over it, and what they are saying goes on being heard.
  private func spokenOver() {
    turn += 1
    spoken = nil
    synth.stopSpeaking(at: .immediate)
    player.stop()
    doing = .listening
  }

  private func sound(_ b: AVAudioPCMBuffer) {
    guard let c = toSixteen, let out = AVAudioPCMBuffer(pcmFormat: Self.sixteen, frameCapacity: AVAudioFrameCount(Double(b.frameLength) * 16000 / b.format.sampleRate) + 32) else { return }
    var given = false
    c.convert(to: out, error: nil) { _, status in
      status.pointee = given ? .noDataNow : .haveData
      given = true
      return b
    }
    guard out.frameLength > 0, let p = out.int16ChannelData?[0] else { return }
    let n = Int(out.frameLength)
    var sum = 0.0
    for i in 0..<n { let v = Double(p[i]) / 32768; sum += v * v }
    let level = (sum / Double(n)).squareRoot(), data = Data(bytes: p, count: n * 2), ms = Double(n) / 16
    words?.append(b)
    DispatchQueue.main.async { self.piece(data, level, ms) }
  }

  private func piece(_ data: Data, _ level: Double, _ ms: Double) {
    onLevel?(min(1, level * 9))
    guard doing == .listening || doing == .speaking && canSpeakOver else { return }
    let speaking = doing == .speaking
    let now = ear.ask(["do": "ear", "ear": ["level": level, "ms": ms, "over": speaking]])["is"] as? String
    before.append(data)
    if before.count > 24000 { before = Data(before.suffix(24000)) }   // three quarters of a second
    switch now {
    case "began":
      over = speaking
      take = MainActor.assumeIsolated { Take(mac, before) }
      if speaking {
        spokenOver()
        onInterrupt?()
      }
    case "speaking": take?.add(data)
    case "ended":
      take?.add(data)
      written(take)
    case "nothing" where doing == .listening:
      noWords()
      doing = .nothing
      onHeard?(Heard(text: "", lang: "", over: false))
    default: break
    }
  }

  private func written(_ t: Take?) {
    guard let t else { return }
    take = nil
    noWords()
    doing = .writing
    let mine = turn, over = over, lang = expected
    Task { @MainActor in
      let said = await t.end(lang)
      guard mine == turn else { return }
      doing = .nothing
      guard let said else {
        log("voice: the Mac did not write down what was said")
        onDeaf?()
        return
      }
      // A noise that was no word: k0 goes on listening.
      if said.text.isEmpty { return over ? (onHeard?(Heard(text: "", lang: "", over: true)) ?? ()) : listen(lang: lang) }
      onHeard?(Heard(text: said.text, lang: said.lang, over: over))
    }
  }

  // ── A word at once ─────────────────────────────────────────────────────────

  private static let atOnce: Set<String> = ["yes", "no", "sì", "si", "stop", "basta", "fermati", "vai", "go", "later", "dopo", "uno", "due", "tre", "quattro", "cinque",
                                            "la uno", "la due", "la tre", "la quattro", "one", "two", "three", "four", "five", "1", "2", "3", "4", "5"]

  private func listenForWords(_ lang: String) {
    noWords()
    guard SFSpeechRecognizer.authorizationStatus() == .authorized, let r = SFSpeechRecognizer(locale: Locale(identifier: lang == "it" ? "it-IT" : "en-US")), r.isAvailable, r.supportsOnDeviceRecognition else { return }
    let ask = SFSpeechAudioBufferRecognitionRequest()
    ask.requiresOnDeviceRecognition = true
    words = ask
    let mine = turn
    wordsTask = r.recognitionTask(with: ask) { [weak self] result, _ in
      guard let text = result?.bestTranscription.formattedString else { return }
      DispatchQueue.main.async {
        guard let self, mine == self.turn, self.doing == .listening || self.doing == .speaking else { return }
        self.sure?.cancel()
        let word = text.lowercased().trimmingCharacters(in: .punctuationCharacters.union(.whitespaces))
        // Over k0 only enough is enough, and at once: there is nothing it could be the beginning of.
        if self.doing == .speaking {
          guard ["stop", "basta", "fermati"].contains(word) else { return }
          self.hush()
          self.onHeard?(Heard(text: word, lang: "", over: false))
          return
        }
        guard Self.atOnce.contains(word) else { return }
        // A moment more, in case it is the beginning of a sentence: "yes, but".
        let sure = DispatchWorkItem { [weak self] in
          guard let self, mine == self.turn, self.doing == .listening else { return }
          self.hush()
          self.onHeard?(Heard(text: word, lang: "", over: false))
        }
        self.sure = sure
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7, execute: sure)
      }
    }
  }

  private func noWords() {
    sure?.cancel()
    sure = nil
    wordsTask?.cancel()
    wordsTask = nil
    words = nil
  }
}

/// One thing being said, on its way to the Mac while it is still being spoken.
@MainActor private final class Take {
  private let mac: CarMac
  private var sound: Data, sent = 0
  private var id: String?
  private var going: Task<Void, Never>?
  private var over = false

  init(_ mac: CarMac, _ sound: Data) {
    self.mac = mac
    self.sound = sound
    push()
  }

  nonisolated func add(_ data: Data) {
    MainActor.assumeIsolated {
      sound.append(data)
      if sound.count - sent > 16000 { push() }   // half a second
    }
  }

  private func push() {
    guard going == nil, !over else { return }
    going = Task { @MainActor in
      await send()
      going = nil
    }
  }

  private func send() async {
    if id == nil { id = await mac.ask("POST", "/api/voice", [:] as [String: Any])?.1["id"] as? String }
    guard let id, sent < sound.count else { return }
    let to = sound.count
    if let (status, _) = await mac.ask("POST", "/api/voice/\(id)?at=\(sent)", sound.subdata(in: sent..<to)), status == 200 { sent = to }
  }

  /// What was said, or `nil` when the Mac could not say.
  func end(_ lang: String) async -> (text: String, lang: String)? {
    over = true
    await going?.value
    for _ in 0..<3 where sent < sound.count { await send() }
    guard let id, sent == sound.count, let (status, said) = await mac.ask("POST", "/api/voice/\(id)/end?lang=\(lang)", [:] as [String: Any]), status == 200 else { return nil }
    return ((said["text"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines), said["lang"] as? String ?? "")
  }

  nonisolated func drop() {
    MainActor.assumeIsolated {
      over = true
      guard let id else { return }
      Task { _ = await mac.ask("DELETE", "/api/voice/\(id)") }
    }
  }
}
