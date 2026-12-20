// Build the Finder background and its icon positions in the same coordinate system.
// No Finder automation, desktop access or local window preferences are needed.
import AppKit

let args = CommandLine.arguments
guard args.count == 3, ["--render", "--verify"].contains(args[2]) else {
    fatalError("Expected a mounted image and --render or --verify.")
}
let root = URL(fileURLWithPath: args[1], isDirectory: true)
// The design is in window points. Finder's icon positions and PNG start below its title bar.
let width = 640, height = 374, titleBar = 32, iconSize = 104
let appX = 175, folderX = width - appX, arrowY = 143
let items = [("Vesivo.app", appX, arrowY - titleBar), ("Applications", folderX, arrowY - titleBar)]

func ink(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat((hex >> 8) & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}

func background() -> Data {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width * 2, pixelsHigh: (height - titleBar) * 2,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = NSSize(width: width, height: height - titleBar)
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)!

    typealias Point = (CGFloat, CGFloat)
    let w = CGFloat(width), h = CGFloat(height)
    func point(_ x: CGFloat, _ y: CGFloat) -> NSPoint { NSPoint(x: x, y: h - y) }
    func path(_ points: [Point], _ color: NSColor, stroke: CGFloat = 0) {
        let line = NSBezierPath()
        line.move(to: point(points[0].0, points[0].1))
        for (x, y) in points.dropFirst() { line.line(to: point(x, y)) }
        color.set()
        if stroke == 0 {
            line.close()
            line.fill()
        } else {
            line.lineWidth = stroke
            line.lineCapStyle = .round
            line.lineJoinStyle = .round
            line.stroke()
        }
    }

    // A fixed seed gives the hills and ripples the same contours on every build.
    var seed: UInt64 = 71
    func sample() -> CGFloat {
        seed = seed &* 6364136223846793005 &+ 1
        return CGFloat(seed >> 32) / 4294967296
    }
    func ridge(_ anchors: [Point], _ tone: Int, _ opacity: CGFloat, _ base: CGFloat) {
        let shape = NSBezierPath()
        shape.move(to: point(-1, base))
        var phase: CGFloat = 0
        for ((x0, y0), (x1, y1)) in zip(anchors, anchors.dropFirst()) {
            for x in stride(from: x0, to: x1, by: 1) {
                let t = (x - x0) / (x1 - x0)
                phase = phase * 0.88 + (sample() - 0.5) * 1.9
                let y = y0 + (y1 - y0) * t + phase + sin(x * 0.15) * 0.7
                shape.line(to: point(x, min(base, y)))
            }
        }
        shape.line(to: point(w + 1, base))
        shape.close()
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        NSGradient(starting: ink(tone, opacity), ending: ink(tone, opacity * 0.20))!
            .draw(from: point(0, anchors.map { $0.1 }.min()!), to: point(0, base), options: [])
        NSGraphicsContext.restoreGraphicsState()
    }

    NSGradient(colors: [ink(0xe5f2f6), ink(0xf7fbfa), ink(0xfffcf4), ink(0xd8ebec)])!
        .draw(in: NSRect(x: 0, y: 0, width: w, height: h), angle: -90)
    let horizon: CGFloat = 300
    ridge([(-1,230),(58,258),(118,246),(162,261),(203,270),(253,263),(304,282),(360,277),
           (406,257),(439,267),(517,239),(541,252),(582,226),(641,207)], 0x84b6c0, 0.36, horizon)
    ridge([(-1,210),(33,226),(73,252),(91,256),(133,280),(180,272),(208,278),(254,285),
           (279,299),(346,291),(413,285),(454,276),(495,271),(564,256),(641,221)], 0x5493aa, 0.40, horizon + 2)
    ridge([(-1,252),(60,274),(88,268),(153,289),(190,293),(235,307),(381,312),(468,279),
           (496,282),(548,262),(585,253),(641,228)], 0x2c7994, 0.46, horizon + 6)
    ridge([(-1,263),(32,277),(71,292),(119,300),(162,313),(430,315),(464,304),(523,288),
           (573,285),(641,254)], 0x155471, 0.63, horizon + 12)
    NSGradient(colors: [ink(0xe1eff0, 0.27), ink(0xecf6f6, 0.54), ink(0xc2dfe5, 0.93)])!
        .draw(in: NSRect(x: 0, y: 0, width: w, height: h - horizon), angle: -90)
    for _ in 0..<485 {
        let x = sample() * w, y = horizon + sample() * (h - horizon)
        let line = [(x, y), (x + sample() * 50 + 2, y)]
        let color = sample() < 0.57 ? ink(0xffffff, sample() * 0.64) : ink(0x448dad, sample() * 0.14 * abs(x - w/2) / (w/2))
        path(line, color, stroke: 0.35 + sample() * 0.65)
    }
    ridge([(-1,275),(24,288),(43,290),(97,307),(141,315),(162,326),(461,340),
           (512,317),(561,304),(597,302),(641,288)], 0x155471, 0.77, horizon + 23)

    // Sailboat and its reflection.
    let boat: CGFloat = 354
    path([(boat-18,326),(boat-5,328),(boat+12,327),(boat+19,325),(boat+12,330),(boat-11,330)], ink(0x154564, 0.85))
    path([(boat,297),(boat,327)], ink(0x154564, 0.85), stroke: 0.9)
    path([(boat-1,298),(boat-4,313),(boat-12,324),(boat-1,323)], ink(0x286386, 0.85))
    path([(boat+2,304),(boat+3,325),(boat+12,324)], ink(0x397e95, 0.60))
    for j in 0..<16 {
        let y = 332 + CGFloat(j) * 1.1, length = (18 - CGFloat(j)) * sample()
        path([(boat - length - sample() * 5, y), (boat + length + sample() * 5, y)],
             ink(0x0a446a, 0.21 - 0.011 * CGFloat(j)), stroke: 0.7)
    }

    // Leave the two draggable icons and their filenames to Finder.
    let y = CGFloat(arrowY)
    path([(287,y),(350,y)], ink(0x1e5778), stroke: 3)
    path([(337,y-13),(350,y),(337,y+13)], ink(0x1e5778), stroke: 3)
    let hint = "拖到右侧即可安装" as NSString
    let style: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 14), .foregroundColor: ink(0x355568)]
    let bounds = hint.size(withAttributes: style)
    hint.draw(at: point((w - bounds.width) / 2, 249 + bounds.height / 2), withAttributes: style)
    return bitmap.representation(using: .png, properties: [:])!
}

private func word(_ value: Int) -> Data {
    withUnsafeBytes(of: UInt16(value).bigEndian) { Data($0) }
}
private func number(_ value: Int) -> Data {
    withUnsafeBytes(of: UInt32(value).bigEndian) { Data($0) }
}

// Use the mounted HFS+ image's real IDs and timestamps. A system-generated
// alias also embeds the path of the build machine and the backing disk image.
// https://mac-alias.readthedocs.io/en/stable/alias_fmt/
func pictureAlias(_ picture: URL) throws -> Data {
    let info = try picture.resourceValues(forKeys: [.volumeNameKey, .volumeCreationDateKey, .creationDateKey, .volumeTotalCapacityKey])
    guard info.volumeName == "Vesivo", let created = info.volumeCreationDate, let saved = info.creationDate,
          let capacity = info.volumeTotalCapacity
        else { fatalError("Expected a mounted Vesivo volume") }
    let volume = "Vesivo", name = picture.lastPathComponent
    func fileID(_ url: URL) throws -> Data {
        let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
        return number((attributes[.systemFileNumber] as! NSNumber).intValue)
    }
    func macTime(_ date: Date) -> Data { number(Int(date.timeIntervalSince1970) + 2082844800) }
    var data = Data(count: 150)
    func put(_ offset: Int, _ bytes: Data) {
        data.replaceSubrange(offset..<(offset + bytes.count), with: bytes)
    }
    func tag(_ id: Int, _ bytes: Data) {
        data += word(id) + word(bytes.count) + bytes
        if !bytes.count.isMultiple(of: 2) { data.append(0) }
    }
    put(6, word(2))
    put(10, Data([UInt8(volume.utf8.count)]) + Data(volume.utf8))
    put(38, macTime(created))
    // Alias Manager reports small HFS+ images (under 2 MiB) as floppy
    // media (4), and normal application images as ejectable disks (5).
    put(42, Data("H+".utf8) + word(capacity < 2 * 1024 * 1024 ? 4 : 5))
    put(46, try fileID(picture.deletingLastPathComponent()))
    put(50, Data([UInt8(name.utf8.count)]) + Data(name.utf8))
    put(114, try fileID(picture))
    put(118, macTime(saved))
    put(130, number(0xffffffff))
    put(134, number(0x4d02))
    tag(16, word(0) + macTime(created) + word(0))
    tag(17, word(0) + macTime(saved) + word(0))
    tag(14, word(name.utf16.count) + name.data(using: .utf16BigEndian)!)
    tag(15, word(volume.utf16.count) + volume.data(using: .utf16BigEndian)!)
    tag(18, Data("/.background/\(name)".utf8))
    tag(19, Data("/Volumes/\(volume)".utf8))
    tag(0xffff, Data())
    put(4, word(data.count))
    return data
}

// A fixed, single-leaf Finder store. Offsets are relative to the four-byte
// prefix. See https://metacpan.org/pod/distribution/Mac-Finder-DSStore/DSStoreFormat.pod
func finderStore(_ picture: URL) throws -> Data {
    func plist(_ values: [String: Any]) throws -> Data {
        try PropertyListSerialization.data(fromPropertyList: values, format: .binary, options: 0)
    }
    let window = try plist([
        "WindowBounds": "{{120, 90}, {\(width), \(height)}}", "ShowToolbar": false,
        "ShowStatusBar": false, "ShowPathbar": false, "ShowSidebar": false,
        "ShowTabView": false, "ContainerShowSidebar": false, "PreviewPaneVisibility": false
    ])
    // Finder can fall back to the user's default sort and icon size if any
    // of the background colour or scroll fields are omitted, even for a PNG.
    let view = try plist([
        "viewOptionsVersion": 1, "arrangeBy": "none", "iconSize": Double(iconSize),
        "textSize": 13.0, "labelOnBottom": true, "showIconPreview": true, "showItemInfo": false,
        "gridSpacing": 54.0, "gridOffsetX": 0.0, "gridOffsetY": 0.0,
        "scrollPositionX": 0.0, "scrollPositionY": 0.0,
        "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
        "backgroundType": 2, "backgroundImageAlias": try pictureAlias(picture)
    ])
    var records = Data(), count = 0
    func add(_ name: String, _ key: String, _ value: Data, type: String = "blob") {
        count += 1
        records += number(name.utf16.count) + name.data(using: .utf16BigEndian)!
        records += Data((key + type).utf8)
        if type == "blob" { records += number(value.count) }
        records += value
    }
    add(".", "bwsp", window)
    add(".", "icvl", Data("icnv".utf8), type: "type")
    add(".", "icvp", view)
    add(".", "vSrn", number(1), type: "long")
    add(".", "vstl", Data("icnv".utf8), type: "type")
    // Keep the hidden artwork clear of the instructions even if dotfiles are shown.
    add(".background", "Iloc", number(width + 100) + number(80) + number(0xffffffff) + number(0xffff0000))
    for (name, x, y) in items.sorted(by: { $0.0.lowercased() < $1.0.lowercased() }) {
        add(name, "Iloc", number(x) + number(y) + number(0xffffffff) + number(0xffff0000))
    }
    // Block 0 = allocator (2 KiB), 1 = tree header (32 B), 2 = leaf (4 KiB).
    let allocator = 2048, leaf = 4096
    var store = number(1) + Data("Bud1".utf8) + number(allocator) + number(2048) + number(allocator)
    store.count = 4 + 32
    store += [2, 0, count, 1, 4096].map(number).reduce(Data(), +)
    store.count = 4 + allocator
    store += [3, 0, allocator | 11, 32 | 5, leaf | 12].map(number).reduce(Data(), +)
    store += Data(count: (256 - 3) * 4)
    store += number(1) + Data([4]) + Data("DSDB".utf8) + number(1)
    for power in 0..<32 {
        let free = (6...10).contains(power) || (13...30).contains(power)
        store += free ? number(1) + number(1 << power) : number(0)
    }
    precondition(store.count <= 4 + leaf && records.count <= 4096 - 8)
    store.count = 4 + leaf
    store += number(0) + number(count) + records
    store.count = 4 + leaf + 4096
    return store
}

let assets = root.appendingPathComponent(".background")
let picture = assets.appendingPathComponent("background.png")
let store = root.appendingPathComponent(".DS_Store")
func verifyBackground() throws {
    // Verify on the final read-only mount, which can have a different path.
    // Never open UI or mount a second image to resolve a broken reference.
    let alias = try pictureAlias(picture)
    guard try Data(contentsOf: store).range(of: alias) != nil,
          let bookmark = CFURLCreateBookmarkDataFromAliasRecord(nil, alias as CFData) else {
        fatalError("Missing Finder background reference")
    }
    var stale = false
    let actual = try URL(resolvingBookmarkData: bookmark.takeRetainedValue() as Data,
                         options: [.withoutUI, .withoutMounting], relativeTo: nil, bookmarkDataIsStale: &stale)
    guard actual.resolvingSymlinksInPath() == picture.resolvingSymlinksInPath() else {
        fatalError("Finder background resolved outside this image")
    }
}

do {
    if args[2] == "--verify" {
        try verifyBackground()
    } else {
        try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: false)
        try background().write(to: picture, options: .withoutOverwriting)
        try finderStore(picture).write(to: store, options: .withoutOverwriting)
    }
} catch {
    FileHandle.standardError.write(Data("DMG layout failed: \(error)\n".utf8))
    exit(1)
}
