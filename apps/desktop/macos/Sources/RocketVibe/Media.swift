import AppKit
import PDFKit
import RocketVibeCore
import RocketVibeKit
import SwiftUI

/// A photo, or a gradient tile of initials when there is none.
struct Avatar: View {
    @Environment(AppModel.self) var app
    let path: String?
    let name: String
    let size: CGFloat
    var symbol: String? = nil
    var glyph: String? = nil
    @State var image: NSImage?

    var body: some View {
        ZStack {
            if let shown {
                AnimatedImage(image: shown)
            } else {
                LinearGradient(colors: Vibe.tile(for: name), startPoint: .topLeading, endPoint: .bottomTrailing)
                if let symbol {
                    Image(systemName: symbol)
                        .font(.system(size: size * 0.42, weight: .bold))
                        .foregroundStyle(Vibe.ink.opacity(0.85))
                } else {
                    Text(glyph ?? initial)
                        .font(.vibeTitle(size * 0.5))
                        .foregroundStyle(Vibe.ink.opacity(0.85))
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: size * 0.28))
        .task(id: "\(path ?? "")#\(app.imagesVersion)") { await load() }
    }

    /// The decoded photo, or the one already in the cache when the row is new.
    var shown: NSImage? {
        if let path,app.media?.current(path)==false{return nil}
        return image ?? path.flatMap { Pictures.cached($0, pixels: Pictures.pixels(size)) }
    }

    var initial: String {
        String(name.trimmingCharacters(in: CharacterSet(charactersIn: "@#")).prefix(1)).uppercased()
    }

    func load() async {
        guard let path, let media = app.media else {
            image = nil
            return
        }
        image = await Pictures.load(path, pixels: Pictures.pixels(size), media: media)
    }
}

/// A room's tile, as GTK's `room_tile` draws it: a neutral lock for an
/// encrypted room without a photo, a lock for a private one, `#` for a
/// channel, the initial for a direct conversation; its photo instead when set.
struct RoomTile: View {
    @Environment(AppModel.self) private var app
    let room: Room
    let size: CGFloat

    var body: some View {
        if room.encrypted && !app.e2eUnlocked && room.avatar == nil {
            Image(systemName: "lock.fill")
                .font(.system(size: size * 0.42, weight: .bold))
                .foregroundStyle(Vibe.ink.opacity(0.8))
                .frame(width: size, height: size)
                .background(LinearGradient(colors: [Vibe.muted, Color(hex: 0x5A5573)], startPoint: .topLeading, endPoint: .bottomTrailing),
                            in: RoundedRectangle(cornerRadius: size * 0.28))
        } else {
            Avatar(path: room.avatar, name: room.name, size: size, symbol: room.kind == "p" ? "lock.fill" : nil,
                   glyph: room.kind == "d" ? nil : "#")
        }
    }
}

/// A server image (an upload, a card's picture), fetched with the session.
struct RemoteImage: View {
    @Environment(AppModel.self) var app
    @Environment(\.accessibilityReduceMotion) var reduceMotion
    let path: String
    var width: CGFloat? = nil
    var height: CGFloat? = nil
    var mode: ContentMode = .fill
    @State var image: NSImage?
    @State var failed = false
    @State var authority:String?
    @State var ownAnimation: Pictures.Animation?

    var pixels: Int {
        guard width != nil || height != nil else { return 0 }
        return Pictures.pixels(max(width ?? 0, height ?? 0))
    }

    var body: some View {
        Group {
            if app.media?.current(path) != false,(!path.hasPrefix("rv-preview:")||authority==app.media?.scope(path)), let shown = image ?? Pictures.cached(path, pixels: pixels) {
                if !reduceMotion, let animation = ownAnimation ?? Pictures.animation(path, pixels: pixels) {
                    TimelineView(.animation(minimumInterval: 0.04)) { context in
                        Image(nsImage: animation.frame(at: context.date)).resizable().aspectRatio(contentMode: mode)
                    }
                } else {
                    Image(nsImage: shown).resizable().aspectRatio(contentMode: mode)
                }
            } else if failed {
                Image(systemName: "photo").foregroundStyle(.secondary)
            } else {
                ProgressView().controlSize(.small)
            }
        }
        .frame(width: width, height: height)
        .background(Vibe.card)
        .clipShape(RoundedRectangle(cornerRadius: mode == .fill ? 12 : 0))
        .task(id: "\(path)#\(app.imagesVersion)#\(app.media?.scope(path) ?? "")") {
            guard let media = app.media else { return }
            let scope=media.scope(path)
            if let loaded = await Pictures.loaded(path, pixels: pixels, media: media) {
                guard scope==media.scope(path),!Task.isCancelled else{return}
                authority=scope
                image = loaded.still
                ownAnimation = loaded.own
                failed=false
            } else {
                failed = true
            }
        }
    }
}

/// The Android layout: natural width clamped, height at the original's ratio, capped.
func displaySize(width: Int64?, height: Int64?, minWidth: CGFloat = 120, maxWidth: CGFloat = 360, maxHeight: CGFloat = 300)
    -> CGSize
{
    let w = min(max(CGFloat(width ?? Int64(maxWidth)), minWidth), maxWidth)
    let ratio = CGFloat(height ?? Int64(w)) / max(CGFloat(width ?? Int64(w)), 1)
    return CGSize(width: w, height: min(max((w * ratio).rounded(), 1), maxHeight))
}

struct ImageViewer: View {
    let path: String
    let title: String?
    @Environment(\.closeModal) var dismiss
    @Environment(AppModel.self) var app
    @State private var zoom = ImageZoom()
    @State private var fitted = CGSize.zero
    @GestureState private var drag = CGSize.zero
    @GestureState private var pinch: CGFloat = 1

    var body: some View {
        ZStack {
            Color.black.opacity(0.85)
                .onTapGesture { dismiss() }
            VStack(spacing: 0) {
                HStack(spacing: 12) {
                    if let title { Text(title).lineLimit(1).truncationMode(.middle) }
                    Spacer()
                    control("minus.magnifyingglass", "viewer.zoom_out") { zoom = zoom.scaled(by: 0.8) }
                        .disabled(zoom.scale <= 1)
                    control("arrow.up.left.and.arrow.down.right", "viewer.fit") { zoom = ImageZoom() }
                    control("plus.magnifyingglass", "viewer.zoom_in") { zoom = zoom.scaled(by: 1.25) }
                        .disabled(zoom.scale >= ImageZoom.maximum)
                    control("xmark", "long.close") { dismiss() }
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                GeometryReader { geometry in
                    picture(in: geometry.size)
                }
                .padding([.horizontal, .bottom], 16)
            }
        }
        .onChange(of: app.imagesVersion) { if app.media?.current(path) == false { dismiss() } }
    }

    private func control(_ symbol: String, _ key: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).frame(width: 28, height: 28).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L(key))
        .help(L(key))
    }

    private func picture(in viewport: CGSize) -> some View {
        let current = zoom.scaled(by: pinch).panned(by: drag, fitted: fitted, viewport: viewport)
        return RemoteImage(path: path, mode: .fit)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { fitted = $0 }
            .contentShape(Rectangle())
            .scaleEffect(current.scale)
            .offset(current.offset)
            .onTapGesture(count: 2, coordinateSpace: .named("photo")) { point in
                let anchor = CGSize(width: point.x - viewport.width / 2, height: point.y - viewport.height / 2)
                zoom = zoom.scale > 1 ? ImageZoom() : zoom.scaled(by: 3, around: anchor)
                    .panned(by: .zero, fitted: fitted, viewport: viewport)
            }
            .gesture(MagnifyGesture()
                .updating($pinch) { gesture, value, _ in value = gesture.magnification }
                .onEnded { zoom = zoom.scaled(by: $0.magnification) })
            .simultaneousGesture(DragGesture(coordinateSpace: .global)
                .updating($drag) { gesture, value, _ in value = gesture.translation }
                .onEnded { zoom = zoom.panned(by: $0.translation, fitted: fitted, viewport: viewport) })
            .frame(width: viewport.width, height: viewport.height)
            .coordinateSpace(.named("photo"))
            .clipped()
    }
}

/// Two or more pictures of one message in a grid (rv-ffi `galleryLayout`),
/// the last shown tile counting the rest.
struct ImageGallery: View {
    let images: [ImageItem]
    let open: (Int) -> Void

    var body: some View {
        if let layout = galleryLayout(count: UInt32(images.count), width: 360, gap: 4) {
            ZStack(alignment: .topLeading) {
                ForEach(Array(layout.tiles.enumerated()), id: \.offset) { _, tile in
                    RemoteImage(path: images[Int(tile.image)].source, width: CGFloat(tile.width), height: CGFloat(tile.height))
                        .overlay {
                            if tile.more > 0 {
                                ZStack {
                                    Color.black.opacity(0.6)
                                    Text("+\(tile.more)").font(.system(size: 26, weight: .heavy)).foregroundStyle(.white)
                                }
                                .clipShape(RoundedRectangle(cornerRadius: 12))
                            }
                        }
                        .contentShape(Rectangle())
                        .pointerStyle(.link)
                        .onTapGesture { open(Int(tile.image)) }
                        .offset(x: CGFloat(tile.x), y: CGFloat(tile.y))
                }
            }
            .frame(width: 360, height: CGFloat(layout.height), alignment: .topLeading)
        }
    }
}

/// A message's pictures full size, from one to the next with the arrows or
/// the Left and Right keys; a click outside the picture closes it.
struct GalleryViewer: View {
    let images: [ImageItem]
    @State var index: Int
    @FocusState private var focused: Bool

    var body: some View {
        let image = images[index]
        let title = ([image.title].compactMap { $0 } + ["\(index + 1) / \(images.count)"]).joined(separator: " · ")
        ImageViewer(path: image.source, title: title)
            .id(index)
            .overlay(alignment: .leading) { arrow("chevron.left", L("viewer.previous"), enabled: index > 0) { step(-1) } }
            .overlay(alignment: .trailing) {
                arrow("chevron.right", L("viewer.next"), enabled: index + 1 < images.count) { step(1) }
            }
            .focusable()
            .focusEffectDisabled()
            .focused($focused)
            .onAppear { focused = true }
            .onKeyPress(.leftArrow) { step(-1); return .handled }
            .onKeyPress(.rightArrow) { step(1); return .handled }
    }

    func step(_ by: Int) {
        index = min(max(index + by, 0), images.count - 1)
    }

    func arrow(_ symbol: String, _ help: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.title).foregroundStyle(.white)
                .padding(12).background(Color.black.opacity(0.45), in: Circle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.3)
        .help(help)
        .padding(16)
    }
}

/// A PDF in PDFKit's own view.
struct PDFReader: View {
    @Environment(\.closeModal) var dismiss
    let url: URL

    var body: some View {
        VStack(spacing: 0) {
            PDFKitView(url: url).frame(minWidth: 640, minHeight: 720)
            HStack {
                Spacer()
                Button(L("actions.cancel")) { dismiss() }
            }
            .padding(8)
        }
    }

    /// The first page drawn at twice the card's width.
    static func firstPage(_ url: URL) -> NSImage? {
        guard let page = PDFDocument(url: url)?.page(at: 0) else { return nil }
        let bounds = page.bounds(for: .mediaBox)
        guard bounds.width > 0, bounds.height > 0 else { return nil }
        let width: CGFloat = 720
        return page.thumbnail(of: CGSize(width: width, height: width * bounds.height / bounds.width), for: .mediaBox)
    }
}

struct PDFKitView: NSViewRepresentable {
    let url: URL
    func makeNSView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.document = PDFDocument(url: url)
        return view
    }
    func updateNSView(_ view: PDFView, context: Context) {
        if view.document?.documentURL != url { view.document = PDFDocument(url: url) }
    }
}

/// Native image view preserves GIF animation in Rocket.Chat image attachments.
struct AnimatedImage: NSViewRepresentable {
    let image: NSImage
    func makeNSView(context: Context) -> NSImageView { let view=NSImageView(); view.animates=true; view.imageScaling = .scaleProportionallyUpOrDown; return view }
    func updateNSView(_ view: NSImageView, context: Context) { if view.image !== image { view.image=image } }
}
