// Helper of mac-e2e.py: prints the events that reach apps, and makes mouse events on request.
//
// Output: "ready <can filter events>", then one line per event. Input, one per line:
// "down", "up", "move DX DY", "goto X Y", "where".
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)

let kinds: [CGEventType] = [.keyDown, .flagsChanged, .scrollWheel, .leftMouseDown, .leftMouseUp]
let mask = kinds.reduce(CGEventMask(0)) { $0 | 1 << $1.rawValue } | 1 << 14  // 14: the special keys

let tap = CGEvent.tapCreate(tap: .cgAnnotatedSessionEventTap, place: .tailAppendEventTap, options: .listenOnly,
                            eventsOfInterest: mask, callback: { _, type, event, _ in
    switch type {
    case .keyDown:
        print("key \(event.getIntegerValueField(.keyboardEventKeycode)) flags \(event.flags.rawValue & 0xFF0000)")
    case .flagsChanged:
        print("modifiers \(event.flags.rawValue & 0xFF0000)")
    case .scrollWheel:
        print("scroll \(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis1)) \(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis2))")
    case .leftMouseDown: print("mouse down")
    case .leftMouseUp: print("mouse up")
    default:
        if type.rawValue == 14, let e = NSEvent(cgEvent: event), e.subtype.rawValue == 8, (e.data1 >> 8) & 0xFF == 0xA {
            print("special \(e.data1 >> 16) fine \(e.modifierFlags.contains([.shift, .option]))")
        }
    }
    return Unmanaged.passUnretained(event)
}, userInfo: nil)
if let tap {
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
}
print("ready \(AXIsProcessTrusted() && tap != nil)")

func pointer() -> CGPoint { CGEvent(source: nil)!.location }
func post(_ type: CGEventType, _ at: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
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
        default: print("unknown \(line)")
        }
    }
    exit(0)
}.start()
CFRunLoopRun()
