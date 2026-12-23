// Helper of mac-e2e.py: prints the events that Margin sends, and makes events on request.
//
// Output: "ready <can filter events>", then one line per event. It listens in two places: before macOS
// handles its own shortcuts (plain lines) and after, where apps are (lines that start with "app").
//
// Input, one per line: "down", "up", "move DX DY", "goto X Y", "where", "key CODE FLAGS", "media CODE".
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)

let kinds: [CGEventType] = [.keyDown, .flagsChanged, .scrollWheel, .leftMouseDown, .leftMouseUp]
let mask = kinds.reduce(CGEventMask(0)) { $0 | 1 << $1.rawValue } | 1 << 14  // 14: the special keys

func describe(_ type: CGEventType, _ event: CGEvent) -> String? {
    switch type {
    case .keyDown: return "key \(event.getIntegerValueField(.keyboardEventKeycode)) flags \(event.flags.rawValue & 0xFF0000)"
    case .flagsChanged: return "modifiers \(event.flags.rawValue & 0xFF0000)"
    case .scrollWheel:
        return "scroll \(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis1)) \(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis2))"
    case .leftMouseDown: return "mouse down"
    case .leftMouseUp: return "mouse up"
    default:
        guard type.rawValue == 14, let e = NSEvent(cgEvent: event), e.subtype.rawValue == 8, (e.data1 >> 8) & 0xFF == 0xA else { return nil }
        return "special \(e.data1 >> 16) fine \(e.modifierFlags.contains([.shift, .option]))"
    }
}

func listen(_ place: CGEventTapLocation, _ callback: @escaping CGEventTapCallBack) -> Bool {
    guard let tap = CGEvent.tapCreate(tap: place, place: .tailAppendEventTap, options: .listenOnly,
                                      eventsOfInterest: mask, callback: callback, userInfo: nil) else { return false }
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
    return true
}
let early = listen(.cgSessionEventTap) { _, type, event, _ in
    if let line = describe(type, event) { print(line) }
    return Unmanaged.passUnretained(event)
}
let late = listen(.cgAnnotatedSessionEventTap) { _, type, event, _ in
    if let line = describe(type, event) { print("app \(line)") }
    return Unmanaged.passUnretained(event)
}
print("ready \(AXIsProcessTrusted() && early && late)")

func pointer() -> CGPoint { CGEvent(source: nil)!.location }
func post(_ type: CGEventType, _ at: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
}
func media(_ code: Int, _ state: Int) {
    NSEvent.otherEvent(with: .systemDefined, location: .zero, modifierFlags: .init(rawValue: UInt(state << 8)), timestamp: 0,
                       windowNumber: 0, context: nil, subtype: 8, data1: code << 16 | state << 8, data2: -1)?
        .cgEvent?.post(tap: .cghidEventTap)
}

Thread {
    while let line = readLine() {
        let w = line.split(separator: " ").map(String.init)
        switch w[0] {
        case "down": post(.leftMouseDown, pointer())
        case "up": post(.leftMouseUp, pointer())
        case "move":
            let p = pointer()
            post(.mouseMoved, CGPoint(x: p.x + Double(w[1])!, y: p.y + Double(w[2])!))
        case "goto": post(.mouseMoved, CGPoint(x: Double(w[1])!, y: Double(w[2])!))
        case "where": print("pointer \(Int(pointer().x)) \(Int(pointer().y))")
        case "key":
            for down in [true, false] {
                let e = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(w[1])!, keyDown: down)
                e?.flags = CGEventFlags(rawValue: UInt64(w[2])!)
                e?.post(tap: .cghidEventTap)
            }
        case "media": media(Int(w[1])!, 0xA); media(Int(w[1])!, 0xB)
        default: print("unknown \(line)")
        }
    }
    exit(0)
}.start()
CFRunLoopRun()
