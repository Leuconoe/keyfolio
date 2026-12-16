import CoreGraphics
import Foundation
import ImageIO

// src/home.rs의 세 키캡을 Finder와 Dock의 각 해상도에 맞게 그린다.
let folder = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let violet = CGColor(srgbRed: 103 / 255, green: 64 / 255, blue: 219 / 255, alpha: 1)
let lilac = CGColor(srgbRed: 140 / 255, green: 108 / 255, blue: 246 / 255, alpha: 1)

func render(_ size: Int, _ url: URL) {
    let context = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    let scale = CGFloat(size) / 1024
    context.scaleBy(x: scale, y: scale)

    func shape(_ rect: CGRect, _ radius: CGFloat, _ color: CGColor) {
        context.setFillColor(color)
        context.addPath(CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil))
        context.fillPath()
    }
    func key(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat) {
        shape(CGRect(x: x, y: y, width: width, height: 252), 72, violet)
        shape(CGRect(x: x + 12, y: y + 72, width: width - 24, height: 180), 56, lilac)
    }
    context.setShadow(offset: CGSize(width: 0, height: -scale * 14), blur: scale * 28)
    shape(CGRect(x: 100, y: 100, width: 824, height: 824), 184, CGColor(gray: 1, alpha: 1))
    context.setShadow(offset: .zero, blur: 0, color: nil)
    key(233, 539, 252)
    key(539, 539, 252)
    key(233, 233, 558)

    let png = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(png, context.makeImage()!, nil)
    precondition(CGImageDestinationFinalize(png), "PNG 저장 실패")
}

for size in [16, 32, 128, 256, 512] {
    let name = "icon_\(size)x\(size)"
    render(size, folder.appendingPathComponent(name + ".png"))
    render(size * 2, folder.appendingPathComponent(name + "@2x.png"))
}
