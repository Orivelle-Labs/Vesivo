// Build the Finder background and its icon positions in the same coordinate system.
// No Finder automation, desktop access or local window preferences are needed.
import AppKit

let args = CommandLine.arguments
guard args.count == 4, ["self-signed", "developer-id"].contains(args[3]) else {
    fatalError("Expected a mounted image, Vesivo SVG or --verify, and distribution.")
}
let root = URL(fileURLWithPath: args[1], isDirectory: true)
let selfSigned = args[3] == "self-signed"
// WindowBounds includes Finder's title bar. Reserve 32 pt above the artwork.
let width = 660, height = 572, iconSize = 92
let appX = 182, folderX = width - appX, dragY = 172, docsY = 392
let items = [
    ("Vesivo.app", appX, dragY), ("Applications", folderX, dragY),
    ("安装 Vesivo.txt", selfSigned ? 142 : appX, docsY),
    ("使用与恢复.md", selfSigned ? 518 : folderX, docsY)
] + (selfSigned ? [("签名信息.txt", width / 2, docsY)] : [])

func ink(_ hex: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat((hex >> 8) & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: 1)
}

func text(_ value: String, _ x: Int, _ top: Int, _ size: CGFloat, _ weight: NSFont.Weight,
          _ color: Int, centered: Bool = false) {
    let style: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: ink(color)
    ]
    let bounds = (value as NSString).size(withAttributes: style)
    let origin = NSPoint(x: CGFloat(x) - (centered ? bounds.width / 2 : 0), y: CGFloat(height - top) - bounds.height)
    (value as NSString).draw(at: origin, withAttributes: style)
}

func background() -> Data {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width * 2, pixelsHigh: height * 2,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = NSSize(width: width, height: height)
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGradient(starting: ink(0xf9fbfe), ending: ink(0xe5eff9))!
        .draw(in: NSRect(origin: .zero, size: bitmap.size), angle: -45)

    text("Vesivo", 46, 23, 27, .bold, 0x103e69)
    text("万事纷至，一苇从容。", 47, 61, 13, .regular, 0x486684)
    guard let logo = NSImage(contentsOfFile: args[2]) else { fatalError("Cannot load Vesivo mark") }
    logo.draw(in: NSRect(x: width - 105, y: height - 80, width: 64, height: 64))
    for y in [94, 324] {
        ink(0xcfdeed).setFill()
        NSRect(x: 46, y: height - y, width: width - 92, height: 1).fill()
    }

    // Leave room for Finder's real filenames under both icons.
    for x in [appX, folderX] {
        let rect = NSRect(x: x - 92, y: height - dragY - 89, width: 184, height: 155)
        let tile = NSBezierPath(roundedRect: rect, xRadius: 23, yRadius: 23)
        NSColor.white.withAlphaComponent(0.85).setFill()
        tile.fill()
        ink(0xd1dfed).setStroke()
        tile.stroke()
    }
    let arrow = NSBezierPath(), mid = width / 2, y = height - dragY
    arrow.move(to: NSPoint(x: mid - 24, y: y))
    arrow.line(to: NSPoint(x: mid + 24, y: y))
    arrow.move(to: NSPoint(x: mid + 14, y: y + 10))
    arrow.line(to: NSPoint(x: mid + 24, y: y))
    arrow.line(to: NSPoint(x: mid + 14, y: y - 10))
    arrow.lineWidth = 3
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    ink(0x3975ab).setStroke()
    arrow.stroke()

    text("将 Vesivo 拖到右侧的「应用程序」文件夹", mid, 274, 15, .semibold, 0x123f6b, centered: true)
    text("Drag Vesivo to Applications", mid, 298, 11, .medium, 0x506e8c, centered: true)
    let notice = selfSigned ? "自签名版本，未经过 Apple 公证。安装前请核对签名信息。" : "安装完成后，请从「应用程序」打开 Vesivo。"
    text(notice, mid, 475, 12, .medium, 0x365675, centered: true)
    text("Apple 芯片 Mac   ·   macOS 15 或更高版本", mid, 497, 11, .regular, 0x546e88, centered: true)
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
        "textSize": 12.0, "labelOnBottom": true, "showIconPreview": true, "showItemInfo": false,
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
