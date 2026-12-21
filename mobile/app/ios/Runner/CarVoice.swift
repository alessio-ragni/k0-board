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

final class CarAudio: NSObject, CarVoice, AVSpeechSynthesizerDelegate {
  private let engine = AVAudioEngine()
  private let player = AVAudioPlayerNode()
  private let synth = AVSpeechSynthesizer()
  /// The system's own way of saying it, for when the engine's does not come out.
  private let plain = AVSpeechSynthesizer()
  /// In the car's own screen, and not the phone's: the sound goes where the car says.
  let inCar: Bool
  private let mac: CarMac
  private let ear: CarCore
  private let log: (String) -> Void

  var onInterrupt: (() -> Void)?
  var onHeard: ((Heard) -> Void)?
  /// `mic` when there is no microphone, `mac` when nobody writes down what was said.
  var onDeaf: ((String) -> Void)?
  /// How loud it is now, 0 to 1, for the wave.
  var onLevel: ((Double) -> Void)?

  private enum Doing { case nothing, speaking, listening, writing }
  private var doing = Doing.nothing
  private var canSpeakOver = false
  private var expected = "en"
  private var turn = 0
  private var pending = 0, written = false
  /// How long the last sentence is, and how loud: for the Mac's log, where the car's sound is read.
  private var seconds = 0.0, peak: Float = 0
  private struct Saying { let text: String, lang: String, over: Bool, done: () -> Void; var tries = 0 }
  private var saying: Saying?
  private var again: DispatchWorkItem?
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
    plain.delegate = self
    let n = NotificationCenter.default
    n.addObserver(self, selector: #selector(reconfigured), name: .AVAudioEngineConfigurationChange, object: engine)
    n.addObserver(self, selector: #selector(interrupted(_:)), name: AVAudioSession.interruptionNotification, object: nil)
  }

  deinit { NotificationCenter.default.removeObserver(self) }

  // ── The audio, held only while it is used ──────────────────────────────────

  private func hold() -> Bool {
    if engine.isRunning { return true }
    // The part that takes k0's voice out of what is heard is what iOS refuses at times: without it k0
    // speaks and listens all the same, and only a touch interrupts.
    return start(clean: true) || start(clean: false)
  }

  private func start(clean wanted: Bool) -> Bool {
    let s = AVAudioSession.sharedInstance()
    do {
      // Not `.spokenAudio`: with recording iOS refuses it, and what is left obeys the silent switch.
      // The speaker is asked for only outside the car, where the voice would go to the earpiece.
      try s.setCategory(.playAndRecord, mode: .voiceChat, options: inCar ? [.allowBluetoothHFP] : [.allowBluetoothHFP, .defaultToSpeaker])
      try s.setActive(true)
      active = true
    } catch {
      log("audio: the session was refused: \(error.localizedDescription)")
      return false
    }
    // k0's own voice is taken out of what is heard. Without it, only a touch interrupts.
    var clean = wanted
    do {
      if engine.inputNode.isVoiceProcessingEnabled != wanted { try engine.inputNode.setVoiceProcessingEnabled(wanted) }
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
      log("audio: the engine did not start\(wanted ? ", trying without echo cancelling" : ""): \(error.localizedDescription)")
      input.removeTap(onBus: 0)
      engine.reset()
      return false
    }
    let out = s.currentRoute.outputs.map { "\($0.portType.rawValue)" }.joined(separator: ","), from = s.currentRoute.inputs.map { "\($0.portType.rawValue)" }.joined(separator: ",")
    log("audio: out \(out), in \(from), volume \(Int(s.outputVolume * 100))%, echo cancelling \(clean ? "on" : "off")\(inCar ? ", in the car" : "")")
    return true
  }
  private var cancelsEcho = false
  private var active = false

  /// The music comes back.
  func release() {
    hush()
    let held = active
    halt()
    guard held else { return }
    active = false
    try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
  }

  private func connect(_ rate: Double) {
    engine.connect(player, to: engine.mainMixerNode, format: AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1))
    playerRate = rate
  }

  /// The way of the sound changed: the car was plugged in or out, or iOS has just made room for the
  /// microphone. The engine throws away what it was about to play, and says nothing of it: the
  /// sentence is said again from its beginning.
  @objc private func reconfigured() {
    DispatchQueue.main.async { [self] in
      guard doing != .nothing else { return }
      // Several come together: only after the last.
      again?.cancel()
      let work = DispatchWorkItem { [self] in
        guard doing != .nothing, doing != .writing else { return }
        halt()
        if let s = saying { return say(s) }
        if !hold() { onDeaf?("mic") }
      }
      again = work
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.2, execute: work)
    }
  }

  private func halt() {
    guard engine.isRunning || player.isPlaying else { return }
    player.stop()
    engine.inputNode.removeTap(onBus: 0)
    engine.stop()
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
    say(Saying(text: text, lang: lang, over: over, done: done))
  }

  private func say(_ what: Saying) {
    var what = what
    what.tries += 1
    turn += 1
    let mine = turn
    doing = .speaking
    expected = what.lang
    saying = what
    synth.stopSpeaking(at: .immediate)
    guard what.tries <= 2, hold() else { return sayPlainly(what) }
    canSpeakOver = what.over && cancelsEcho
    _ = ear.ask(["do": "ear", "ear": ["reset": true]])
    pending = 0
    written = false
    seconds = 0
    peak = 0
    if canSpeakOver { listenForWords(what.lang) }
    let u = AVSpeechUtterance(string: what.text)
    u.voice = Self.voice(what.lang)
    synth.write(u) { [weak self] b in
      guard let self, let b = b as? AVAudioPCMBuffer else { return }
      DispatchQueue.main.async {
        guard mine == self.turn else { return }
        // The end is an empty piece, or, since iOS 27, one of a single sample.
        if b.frameLength > 1 { return self.play(b, mine) }
        self.written = true
        self.finished(mine)
        // It should be over when the sound is: if it is not, it did not come out.
        self.unless(mine, after: self.seconds + 3, "it did not come out")
      }
    }
    unless(mine, after: 6, "no voice for \(what.lang)") { self.seconds == 0 }
  }

  private func unless(_ mine: Int, after s: Double, _ why: String, _ still: @escaping () -> Bool = { true }) {
    DispatchQueue.main.asyncAfter(deadline: .now() + s) { [weak self] in
      guard let self, mine == self.turn, self.doing == .speaking, let what = self.saying, still() else { return }
      self.log("audio: \(why), after \(what.tries) \(what.tries == 1 ? "try" : "tries")")
      self.halt()
      self.say(what)
    }
  }

  /// Without the engine, and so without being spoken over; but heard.
  private func sayPlainly(_ what: Saying) {
    halt()
    canSpeakOver = false
    let s = AVAudioSession.sharedInstance()
    do {
      try s.setCategory(.playback, mode: .spokenAudio)
      try s.setActive(true)
      active = true
    } catch { log("audio: not even plainly: \(error.localizedDescription)") }
    log("audio: said plainly, from " + s.currentRoute.outputs.map(\.portType.rawValue).joined(separator: ","))
    let u = AVSpeechUtterance(string: what.text)
    u.voice = Self.voice(what.lang)
    plain.speak(u)
  }

  func speechSynthesizer(_ s: AVSpeechSynthesizer, didFinish u: AVSpeechUtterance) {
    DispatchQueue.main.async { [self] in
      guard doing == .speaking, let what = saying, what.text == u.speechString else { return }
      saying = nil
      doing = .nothing
      what.done()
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
    seconds += Double(out.frameLength) / out.format.sampleRate
    if let p = out.floatChannelData?[0] { for i in stride(from: 0, to: Int(out.frameLength), by: 8) { peak = max(peak, abs(p[i])) } }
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

  private func told(_ how: String) {
    log(String(format: "audio: %.1f s, as loud as %.2f, ", seconds, peak) + how + ", from " + AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portType.rawValue).joined(separator: ","))
  }

  private func finished(_ mine: Int) {
    guard mine == turn, pending == 0, seconds > 0, let what = saying else { return }
    guard written else {
      // Nothing left to play, and the end was not said: when nothing more comes, that was it.
      let sofar = seconds
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
        guard let self, mine == self.turn, self.pending == 0, self.seconds == sofar else { return }
        self.written = true
        self.finished(mine)
      }
      return
    }
    saying = nil
    doing = .nothing
    told("said all of it")
    what.done()
  }

  func hush() {
    turn += 1
    again?.cancel()
    saying = nil
    doing = .nothing
    synth.stopSpeaking(at: .immediate)
    plain.stopSpeaking(at: .immediate)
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
    guard hold() else { onDeaf?("mic"); return }
    turn += 1
    doing = .listening
    over = false
    _ = ear.ask(["do": "ear", "ear": ["reset": true]])
    listenForWords(lang)
  }

  /// k0 stops speaking for whoever speaks over it, and what they are saying goes on being heard.
  private func spokenOver() {
    told("stopped by a voice over it")
    turn += 1
    saying = nil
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
        onDeaf?("mac")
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
