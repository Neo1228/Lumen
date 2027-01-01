// Draws the paragraphs of `text_weight.py` with CoreText into offscreen bitmaps (no window and
// no permission prompt), as the platform's own text at the same sizes.
//
//   swiftc -O scripts/perf/text_weight_coretext.swift -o /tmp/ct && /tmp/ct PROBE_DIR OUT_DIR
import CoreGraphics
import CoreText
import Foundation

let lines = [
    "illilil hnmu minimum hill",
    "The quick brown fox, 0123456789",
    "다람쥐 헌 쳇바퀴에 타고파 작업 검토",
    "Lumen 편집기에서 agent 작업을 검토합니다",
]
let args = CommandLine.arguments
let probe = args[1]
let out = args[2]

func descriptor(_ path: String) -> CTFontDescriptor {
    let data = FileManager.default.contents(atPath: path)! as CFData
    return CTFontManagerCreateFontDescriptorFromData(data)!
}
let geist = descriptor("assets/fonts/Geist-Regular.ttf")
let korean = descriptor("assets/fonts/PretendardVariable.ttf")
let cascade = CTFontDescriptorCreateCopyWithAttributes(
    geist, [kCTFontCascadeListAttribute: [korean]] as CFDictionary)
let space = CGColorSpace(name: CGColorSpace.sRGB)!

let index = try! String(contentsOfFile: probe + "/index.txt", encoding: .utf8)
try! index.write(toFile: out + "/index.txt", atomically: true, encoding: .utf8)
for row in index.split(separator: "\n") {
    let f = row.split(separator: " ")
    let name = String(f[0])
    let width = Int(f[1])!
    let height = Int(f[2])!
    let bg = CGFloat(Int(f[3])!) / 255
    let fg = CGFloat(Int(f[4])!) / 255
    let parts = name.split(separator: "-")
    let size = CGFloat(Double(parts[1])! * Double(parts[2])!)
    let font = CTFontCreateWithFontDescriptor(cascade, size, nil)
    let ctx = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.setFillColor(CGColor(colorSpace: space, components: [bg, bg, bg, 1])!)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    let color = CGColor(colorSpace: space, components: [fg, fg, fg, 1])!
    let band = height / lines.count
    for (i, text) in lines.enumerated() {
        let attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): font,
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): color,
        ]
        let line = CTLineCreateWithAttributedString(
            NSAttributedString(string: text, attributes: attributes))
        ctx.textPosition = CGPoint(
            x: 0, y: CGFloat(height - i * band) - (size * 1.35).rounded())
        CTLineDraw(line, ctx)
    }
    let pixels = ctx.data!.bindMemory(to: UInt8.self, capacity: width * height * 4)
    var grey = [UInt8](repeating: 0, count: width * height)
    for i in 0..<(width * height) { grey[i] = pixels[i * 4 + 1] }
    try! Data(grey).write(to: URL(fileURLWithPath: out + "/" + name + ".gray"))
}
