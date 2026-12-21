// k0 Car: k0 on the car's screen, through CarPlay. Here only what CarPlay draws: what is on it is
// said by the shared core, through `CarDriver`.

import CarPlay
import Speech
import UIKit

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
private func wave(_ mode: String) -> UIImage {
  let ink = mode == "listening" ? UIColor(0x4C8DF0) : mode == "thinking" ? UIColor(0x9A9AA2) : UIColor(0xEC8E6D)
  let frames = (0..<8).map { f -> UIImage in
    UIGraphicsImageRenderer(size: CGSize(width: 150, height: 120)).image { _ in
      ink.setFill()
      for i in 0..<5 {
        let phase: Double = Double(f) * Double.pi / 8 + Double(i) * 0.9
        let h: Double = 24 + (mode == "thinking" ? 20 : 80) * abs(sin(phase))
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
  private var driver: CarDriver?
  private var shown: NSDictionary?
  private var alert = false
  /// Whether k0 is on a car's screen now: then the app's driving mode leaves it the voice.
  private(set) static var connected = false

  func templateApplicationScene(_ scene: CPTemplateApplicationScene, didConnect controller: CPInterfaceController) {
    ui = controller
    Self.connected = true
    DriveChannel.shared?.carCame()
    SFSpeechRecognizer.requestAuthorization { _ in }
    let d = CarDriver(inCar: true)
    d.onScreen = { [weak self] in self?.draw($0) }
    driver = d
    d.start()
  }

  func templateApplicationScene(_ scene: CPTemplateApplicationScene, didDisconnectInterfaceController controller: CPInterfaceController) {
    driver?.stop()
    driver = nil
    Self.connected = false
    ui = nil
    shown = nil
  }

  // Drawn only when it changed: CarPlay limits how often a screen may change.
  private func draw(_ screen: [String: Any]) {
    let now = NSDictionary(dictionary: screen)
    guard let ui, now != shown else { return }
    shown = now
    if screen["kind"] as? String == "away" {
      if !alert {
        alert = true
        let a = CPAlertTemplate(titleVariants: [screen["title"] as? String ?? ""], actions: [
          CPAlertAction(title: screen["again"] as? String ?? "Try again", style: .default) { [weak self] _ in
            self?.alert = false
            self?.shown = nil
            ui.dismissTemplate(animated: true, completion: nil)
            Task { await self?.driver?.look() }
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
    switch screen["kind"] as? String ?? "home" {
    case "list", "choices":
      let rows = (screen["rows"] as? [[String: Any]] ?? []).map { r -> CPListItem in
        let image = r["on"] as? Bool == true ? UIImage(systemName: "checkmark.circle.fill")
          : (r["number"] as? Int).flatMap { UIImage(systemName: "\($0).circle") } ?? (r["mic"] != nil ? UIImage(systemName: "mic") : dot(r["tint"] as? String ?? ""))
        let item = CPListItem(text: r["title"] as? String, detailText: r["detail"] as? String, image: image)
        item.handler = { [weak self] _, done in
          self?.tap(r)
          done()
        }
        return item
      }
      let list = CPListTemplate(title: screen["title"] as? String, sections: [CPListSection(items: rows)])
      list.emptyViewTitleVariants = [screen["empty"] as? String ?? ""]
      template = list
    case "voice":
      template = voice(screen)
    default:
      let cells = (screen["cells"] as? [[String: Any]] ?? []).map { c -> CPGridButton in
        let tint = c["tint"] as? String ?? "grey", count = c["badge"] as? Int ?? 0
        let symbol = ["approve": "checkmark.shield", "ask": "questionmark.bubble", "turn": "flag"][tint] ?? "plus"
        return CPGridButton(titleVariants: [(c["label"] as? String ?? "") + (count > 0 ? " · \(count)" : "")], image: round(symbol, tint: tint)) { [weak self] _ in self?.tap(c) }
      }
      template = CPGridTemplate(title: screen["title"] as? String, gridButtons: cells)
    }
    if let bars = template as? CPBarButtonProviding {
      bars.leadingNavigationBarButtons = bar(screen["left"])
      bars.trailingNavigationBarButtons = bar(screen["right"])
    }
    ui.setRootTemplate(template, animated: false, completion: nil)
  }

  private func bar(_ b: Any?) -> [CPBarButton] {
    guard let b = b as? [String: Any], let label = b["label"] as? String else { return [] }
    let button = CPBarButton(title: b["on"] as? Bool == true ? "● " + label : label) { [weak self] _ in self?.tap(b) }
    button.isEnabled = b["off"] as? Bool != true
    return [button]
  }

  private func tap(_ b: [String: Any]) { driver?.tap(b["action"] as? String ?? "", b["x"] as? String ?? "") }

  private func voice(_ screen: [String: Any]) -> CPVoiceControlTemplate {
    let mode = screen["mode"] as? String ?? "speaking"
    let state = CPVoiceControlState(identifier: mode, titleVariants: [screen["title"] as? String ?? ""], image: wave(mode), repeats: true)
    var buttons = screen["buttons"] as? [[String: Any]] ?? []
    if #available(iOS 26.4, *) {
      // The corners are the voice screen's since iOS 26.4, and only for whoever asks for them this way:
      // this app also runs on older phones, and to the compiler they are not there.
      let template = CPVoiceControlTemplate(voiceControlStates: [state])
      let left = Selector(("setLeadingNavigationBarButtons:")), right = Selector(("setTrailingNavigationBarButtons:"))
      let corners = template.responds(to: left) && template.responds(to: right)
      // With no corners there would be no way out: one of the two big buttons is always Stop.
      if !corners, !buttons.contains(where: { $0["action"] as? String == "stop" }), let stop = screen["stop"] as? [String: Any] {
        buttons = Array(buttons.prefix(1)) + [stop]
      }
      state.actionButtons = buttons.prefix(CPVoiceControlState.maximumActionButtonCount).map { b in
        let button = CPButton(image: UIImage(systemName: Self.symbol(b["action"] as? String)) ?? UIImage()) { [weak self] _ in self?.tap(b) }
        button.title = b["label"] as? String
        return button
      }
      let out = CPVoiceControlTemplate(voiceControlStates: [state])
      if corners {
        out.perform(left, with: bar(screen["left"]))
        out.perform(right, with: bar(screen["right"]))
      }
      return out
    }
    return CPVoiceControlTemplate(voiceControlStates: [state])
  }

  private static func symbol(_ action: String?) -> String {
    ["yes": "checkmark", "no": "xmark", "later": "clock", "stop": "stop.fill", "choices": "list.number"][action ?? ""] ?? "circle"
  }
}
