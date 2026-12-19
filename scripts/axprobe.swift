import ApplicationServices
import Foundation
let valueLen = Int(ProcessInfo.processInfo.environment["AXPROBE_VALUE_LEN"] ?? "") ?? 30
let pid = pid_t(CommandLine.arguments.count > 1 ? Int(CommandLine.arguments[1]) ?? 0 : 0)
let app = AXUIElementCreateApplication(pid)
func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    let err = AXUIElementCopyAttributeValue(el, name as CFString, &value)
    return err == .success ? value : nil
}
func walk(_ el: AXUIElement, _ depth: Int, _ maxDepth: Int) {
    let role = attr(el, kAXRoleAttribute) as? String ?? "-"
    let title = attr(el, kAXTitleAttribute) as? String ?? ""
    let desc = attr(el, kAXDescriptionAttribute) as? String ?? ""
    let val = attr(el, kAXValueAttribute) as? String ?? ""
    let help = attr(el, kAXHelpAttribute) as? String ?? ""
    let sub = attr(el, kAXSubroleAttribute) as? String ?? ""
    let num = (attr(el, kAXValueAttribute) as? NSNumber).map { "\($0)" } ?? ""
    let sel = attr(el, kAXSelectedTextRangeAttribute).map { "\($0)" } ?? ""
    let focused = (attr(el, kAXFocusedAttribute) as? Bool) == true ? " FOCUSED" : ""
    let ident = attr(el, "AXIdentifier") as? String ?? ""
    let live = attr(el, "AXARIALive") as? String ?? ""
    if role == "AXMenuBar" { return }
    if depth <= maxDepth {
        print(String(repeating: "  ", count: depth) + "\(role) title=\(title.prefix(40)) desc=\(desc.prefix(40)) val=\(val.prefix(valueLen)) num=\(num) sub=\(sub) sel=\(sel.prefix(24)) help=\(help.prefix(30)) id=\(ident) live=\(live)\(focused)")
    }
    if depth >= maxDepth { return }
    if let children = attr(el, kAXChildrenAttribute) as? [AXUIElement] {
        for child in children.prefix(40) { walk(child, depth + 1, maxDepth) }
    }
}
print("trusted=\(AXIsProcessTrusted()) app=\(pid)")
// Start at the windows: the application element also lists the menu bar.
let windows = attr(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
print("windows=\(windows.count)")
for window in windows { walk(window, 0, 9) }
