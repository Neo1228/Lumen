// macOS accessibility and input helper for the runtime end-to-end check.
//
// Uses the same AXUIElement API a screen reader uses, and CGEvent for keyboard input.
// Commands:
//   dump <pid> <out.tsv>          write the tree: depth, role, id, title, value, focused
//   press <pid> <id>              AXPress on the element with the given AXIdentifier
//   type <pid> <text>             activate the app and type text
//   key <pid> cmd+comma|escape|return
//   screenshot <pid> <out.png>    capture the app window with screencapture
//   windowid <pid>                print the CGWindowNumber of the app's main window

import ApplicationServices
import AppKit
import CoreGraphics
import Foundation

func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    let err = AXUIElementCopyAttributeValue(el, name as CFString, &value)
    return err == .success ? value : nil
}

func clean(_ value: AnyObject?) -> String {
    guard let value else { return "" }
    let text = String(describing: value)
    return text
        .replacingOccurrences(of: "\t", with: " ")
        .replacingOccurrences(of: "\r", with: " ")
        .replacingOccurrences(of: "\n", with: " ")
        .trimmingCharacters(in: .whitespacesAndNewlines)
}

func elementId(_ el: AXUIElement) -> String {
    clean(attr(el, "AXIdentifier"))
}

func windows(of pid: pid_t) -> [AXUIElement] {
    let app = AXUIElementCreateApplication(pid)
    return (attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
}

func walk(_ el: AXUIElement, _ depth: Int, _ lines: inout [String], _ count: inout Int) {
    if count >= 5000 || depth > 40 { return }
    count += 1
    let role = clean(attr(el, kAXRoleAttribute))
    let ident = elementId(el)
    let title = clean(attr(el, kAXTitleAttribute))
    let desc = clean(attr(el, kAXDescriptionAttribute))
    let value = clean(attr(el, kAXValueAttribute))
    let focused = (attr(el, kAXFocusedAttribute) as? Bool) == true ? "focused" : "-"
    let displayTitle = title.isEmpty ? desc : title
    let displayValue = value.isEmpty && role == "AXStaticText" ? "" : value
    lines.append([String(depth), role, ident, displayTitle, displayValue, focused].joined(separator: "\t"))
    if let children = attr(el, kAXChildrenAttribute) as? [AXUIElement] {
        for child in children.prefix(1000) {
            walk(child, depth + 1, &lines, &count)
        }
    }
}

func findById(_ el: AXUIElement, _ wanted: String, _ depth: Int) -> AXUIElement? {
    if elementId(el) == wanted { return el }
    if depth > 40 { return nil }
    if let children = attr(el, kAXChildrenAttribute) as? [AXUIElement] {
        for child in children {
            if let found = findById(child, wanted, depth + 1) { return found }
        }
    }
    return nil
}

func activate(_ pid: pid_t) {
    if let app = NSRunningApplication(processIdentifier: pid) {
        app.activate(options: [.activateAllWindows])
    }
    usleep(200_000)
}

func postKey(_ code: CGKeyCode, _ flags: CGEventFlags, _ pid: pid_t) {
    let source = CGEventSource(stateID: .hidSystemState)
    if let down = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true) {
        down.flags = flags
        down.post(tap: .cghidEventTap)
    }
    usleep(30_000)
    if let up = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: false) {
        up.flags = flags
        up.post(tap: .cghidEventTap)
    }
    usleep(40_000)
}

func typeText(_ text: String, _ pid: pid_t) {
    let source = CGEventSource(stateID: .hidSystemState)
    for scalar in text.utf16 {
        var chars = [scalar]
        if let down = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: true) {
            down.keyboardSetUnicodeString(stringLength: 1, unicodeString: &chars)
            down.post(tap: .cghidEventTap)
        }
        usleep(12_000)
        if let up = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: false) {
            up.keyboardSetUnicodeString(stringLength: 1, unicodeString: &chars)
            up.post(tap: .cghidEventTap)
        }
        usleep(12_000)
    }
}

func windowNumber(_ pid: pid_t) -> CGWindowID? {
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let info = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }
    var best: (CGWindowID, Int)?
    for entry in info {
        guard let owner = entry[kCGWindowOwnerPID as String] as? Int, owner == Int(pid) else { continue }
        guard let layer = entry[kCGWindowLayer as String] as? Int, layer == 0 else { continue }
        guard let number = entry[kCGWindowNumber as String] as? CGWindowID else { continue }
        let bounds = entry[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let width = (bounds["Width"] as? Double) ?? 0
        let height = (bounds["Height"] as? Double) ?? 0
        let area = Int(width * height)
        if best == nil || area > best!.1 { best = (number, area) }
    }
    return best?.0
}

func screenshot(_ pid: pid_t, _ outPath: String) -> Int32 {
    guard let number = windowNumber(pid) else {
        fputs("macos_ax: no window for pid \(pid)\n", stderr)
        return 2
    }
    let task = Process()
    task.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    task.arguments = ["-x", "-o", "-l", String(number), outPath]
    do {
        try task.run()
        task.waitUntilExit()
    } catch {
        fputs("macos_ax: screencapture failed: \(error)\n", stderr)
        return 2
    }
    return task.terminationStatus
}

let args = CommandLine.arguments
guard args.count >= 3, let pidValue = Int32(args[2]) else {
    fputs("usage: macos_ax <dump|press|type|key|screenshot|windowid> <pid> [args]\n", stderr)
    exit(64)
}
let pid = pid_t(pidValue)
let command = args[1]

switch command {
case "dump":
    guard args.count >= 4 else { exit(64) }
    let outPath = args[3]
    let wins = windows(of: pid)
    var lines: [String] = []
    var count = 0
    for window in wins {
        let title = clean(attr(window, kAXTitleAttribute))
        lines.append(["0", "AXWindow", elementId(window), title, "", (attr(window, kAXFocusedAttribute) as? Bool) == true ? "focused" : "-"].joined(separator: "\t"))
        count += 1
        if let children = attr(window, kAXChildrenAttribute) as? [AXUIElement] {
            for child in children {
                walk(child, 1, &lines, &count)
            }
        }
    }
    let text = lines.joined(separator: "\n") + (lines.isEmpty ? "" : "\n")
    do {
        try text.write(toFile: outPath, atomically: true, encoding: .utf8)
    } catch {
        fputs("macos_ax: cannot write \(outPath): \(error)\n", stderr)
        exit(2)
    }
    print("macos_ax: windows=\(wins.count) nodes=\(count) trusted=\(AXIsProcessTrusted())")
case "press":
    guard args.count >= 4 else { exit(64) }
    let wanted = args[3]
    for window in windows(of: pid) {
        if let found = findById(window, wanted, 0) {
            let result = AXUIElementPerformAction(found, kAXPressAction as CFString)
            if result == .success {
                print("pressed \(wanted)")
                exit(0)
            }
            fputs("macos_ax: AXPress failed: \(result.rawValue)\n", stderr)
            exit(1)
        }
    }
    fputs("macos_ax: no element with id \(wanted)\n", stderr)
    exit(1)
case "type":
    guard args.count >= 4 else { exit(64) }
    activate(pid)
    typeText(args[3], pid)
case "key":
    guard args.count >= 4 else { exit(64) }
    activate(pid)
    switch args[3] {
    case "cmd+comma":
        postKey(43, .maskCommand, pid)
    case "escape":
        postKey(53, [], pid)
    case "return":
        postKey(36, [], pid)
    case "tab":
        postKey(48, [], pid)
    default:
        fputs("macos_ax: unknown key \(args[3])\n", stderr)
        exit(64)
    }
case "screenshot":
    guard args.count >= 4 else { exit(64) }
    exit(screenshot(pid, args[3]))
case "windowid":
    if let number = windowNumber(pid) {
        print(number)
    } else {
        exit(2)
    }
default:
    fputs("macos_ax: unknown command \(command)\n", stderr)
    exit(64)
}
