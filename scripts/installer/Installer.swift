import AppKit
import SwiftUI

private let installPath = "/Applications/dCleaner.app"
private let quarantineCommand = "xattr -dr com.apple.quarantine /Applications/dCleaner.app"

private struct InstallError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

final class InstallerModel: ObservableObject {
    @Published var installed: Bool = FileManager.default.fileExists(atPath: installPath)
    @Published var busy = false
    @Published var progress: Double = 0
    @Published var status = ""
    @Published var failure: String?
    @Published var copied = false

    private var copyToken = 0

    var sourceApp: String {
        Bundle.main.bundleURL
            .deletingLastPathComponent()
            .appendingPathComponent("dCleaner.app")
            .path
    }

    var sourceAvailable: Bool {
        FileManager.default.fileExists(atPath: sourceApp)
    }

    func copyCommand() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(quarantineCommand, forType: .string)
        copyToken += 1
        let token = copyToken
        copied = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { [weak self] in
            guard let self, self.copyToken == token else { return }
            self.copied = false
        }
    }

    func openApp() {
        NSWorkspace.shared.open(URL(fileURLWithPath: installPath))
    }

    func install() {
        guard !busy else { return }
        let source = sourceApp
        guard FileManager.default.fileExists(atPath: source) else {
            failure = "dCleaner.app was not found next to Install dCleaner. Drag dCleaner to Applications instead, or copy the command below."
            return
        }

        busy = true
        failure = nil
        progress = 0.08
        status = "Preparing…"

        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let report: (String, Double) -> Void = { text, value in
                DispatchQueue.main.async {
                    self?.status = text
                    self?.progress = value
                }
            }

            do {
                let fm = FileManager.default
                report("Copying dCleaner.app into Applications…", 0.3)
                do {
                    if fm.fileExists(atPath: installPath) {
                        try fm.removeItem(atPath: installPath)
                    }
                    try fm.copyItem(atPath: source, toPath: installPath)
                } catch {
                    report("Requesting administrator access…", 0.4)
                    try InstallerModel.runPrivileged(source: source, target: installPath)
                }

                report("Removing the macOS quarantine flag…", 0.8)
                try InstallerModel.runProcess("/usr/bin/xattr", ["-dr", "com.apple.quarantine", installPath])

                report("Finishing up…", 0.95)
                guard fm.fileExists(atPath: installPath) else {
                    throw InstallError(message: "dCleaner.app was not found in Applications after copying.")
                }
                DispatchQueue.main.async {
                    self?.busy = false
                    self?.progress = 1
                    self?.status = "dCleaner is ready in Applications."
                    self?.installed = true
                }
            } catch {
                DispatchQueue.main.async {
                    self?.busy = false
                    self?.progress = 0
                    self?.status = ""
                    self?.failure = error.localizedDescription
                    self?.installed = FileManager.default.fileExists(atPath: installPath)
                }
            }
        }
    }

    private static func runPrivileged(source: String, target: String) throws {
        let shell = "rm -rf \(quoted(target)) && ditto \(quoted(source)) \(quoted(target)) && xattr -dr com.apple.quarantine \(quoted(target))"
        let escaped = shell
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        let script = "do shell script \"\(escaped)\" with administrator privileges"
        try runProcess("/usr/bin/osascript", ["-e", script])
    }

    private static func quoted(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    private static func runProcess(_ path: String, _ arguments: [String]) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = arguments
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            let output = String(data: data, encoding: .utf8)?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            throw InstallError(message: output.isEmpty ? "The command failed: \(path)" : output)
        }
    }
}

private enum Palette {
    static let bg = Color(red: 0.043, green: 0.063, blue: 0.118)
    static let panel = Color(red: 0.090, green: 0.125, blue: 0.196)
    static let panelBorder = Color(red: 0.216, green: 0.275, blue: 0.365)
    static let text = Color(red: 0.949, green: 0.957, blue: 0.976)
    static let subtext = Color(red: 0.647, green: 0.706, blue: 0.796)
    static let muted = Color(red: 0.463, green: 0.518, blue: 0.600)
    static let cyan = Color(red: 0.220, green: 0.741, blue: 0.973)
    static let indigo = Color(red: 0.388, green: 0.400, blue: 0.945)
    static let amber = Color(red: 0.984, green: 0.749, blue: 0.141)
    static let amberText = Color(red: 0.992, green: 0.882, blue: 0.663)
    static let green = Color(red: 0.298, green: 0.851, blue: 0.392)
}

private struct CardModifier: ViewModifier {
    var fill: Color = Palette.panel
    var stroke: Color = Palette.panelBorder

    func body(content: Content) -> some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(fill))
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(stroke, lineWidth: 1)
            )
    }
}

private extension View {
    func card(fill: Color = Palette.panel, stroke: Color = Palette.panelBorder) -> some View {
        modifier(CardModifier(fill: fill, stroke: stroke))
    }
}

private struct PrimaryButtonStyle: ButtonStyle {
    var enabled = true

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 13, weight: .semibold))
            .foregroundColor(.white)
            .padding(.horizontal, 16)
            .frame(height: 34)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: enabled
                                ? [Palette.cyan, Palette.indigo]
                                : [Palette.panelBorder, Palette.panelBorder],
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                    )
                    .opacity(configuration.isPressed ? 0.82 : 1)
            )
            .opacity(enabled ? 1 : 0.65)
    }
}

private struct SecondaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 13, weight: .medium))
            .foregroundColor(Palette.text)
            .padding(.horizontal, 14)
            .frame(height: 34)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(Palette.panelBorder.opacity(configuration.isPressed ? 0.9 : 0.5))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .strokeBorder(Palette.panelBorder, lineWidth: 1)
            )
    }
}

struct ContentView: View {
    @ObservedObject var model: InstallerModel

    private var appIcon: NSImage {
        if let url = Bundle.main.url(forResource: "AppIcon", withExtension: "icns"),
           let image = NSImage(contentsOf: url) {
            return image
        }
        return NSApp.applicationIconImage ?? NSImage()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            header
            installCard
            hintCard
            footer
        }
        .padding(22)
        .frame(width: 520, height: 510, alignment: .top)
        .background(
            ZStack {
                Palette.bg
                LinearGradient(
                    colors: [Palette.cyan.opacity(0.16), Color.clear, Palette.indigo.opacity(0.12)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
            }
        )
        .preferredColorScheme(.dark)
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(nsImage: appIcon)
                .resizable()
                .interpolation(.high)
                .frame(width: 62, height: 62)
            VStack(alignment: .leading, spacing: 3) {
                Text("dCleaner")
                    .font(.system(size: 24, weight: .bold))
                    .foregroundColor(Palette.text)
                Text("Disk usage analyzer for macOS")
                    .font(.system(size: 13))
                    .foregroundColor(Palette.subtext)
            }
            Spacer(minLength: 8)
            statusPill
        }
    }

    private var statusPill: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(model.installed ? Palette.green : Palette.muted)
                .frame(width: 7, height: 7)
            Text(model.installed ? "Installed" : "Not installed")
                .font(.system(size: 11.5, weight: .medium))
                .foregroundColor(model.installed ? Palette.green : Palette.subtext)
        }
        .padding(.horizontal, 10)
        .frame(height: 26)
        .background(Capsule().fill(Palette.panel))
        .overlay(Capsule().strokeBorder(Palette.panelBorder, lineWidth: 1))
    }

    private var installCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "arrow.down.circle.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(Palette.cyan)
                Text("Install dCleaner")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(Palette.text)
            }

            Text("Copies dCleaner into Applications and removes the macOS quarantine flag, so it opens normally without using Terminal.")
                .font(.system(size: 12.5))
                .foregroundColor(Palette.subtext)
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)

            if model.busy || model.installed {
                VStack(alignment: .leading, spacing: 6) {
                    if model.busy {
                        GeometryReader { geo in
                            ZStack(alignment: .leading) {
                                Capsule().fill(Palette.panelBorder.opacity(0.5))
                                Capsule()
                                    .fill(
                                        LinearGradient(
                                            colors: [Palette.cyan, Palette.indigo],
                                            startPoint: .leading,
                                            endPoint: .trailing
                                        )
                                    )
                                    .frame(width: max(5, geo.size.width * min(max(model.progress, 0), 1)))
                            }
                        }
                        .frame(height: 5)
                    }
                    HStack(spacing: 6) {
                        if model.installed && !model.busy {
                            Image(systemName: "checkmark.circle.fill")
                                .font(.system(size: 12))
                                .foregroundColor(Palette.green)
                        }
                        Text(model.busy ? model.status : (model.installed ? "dCleaner is ready in Applications." : ""))
                            .font(.system(size: 11.5))
                            .foregroundColor(model.installed && !model.busy ? Palette.green : Palette.subtext)
                            .lineLimit(2)
                    }
                }
            }

            if let failure = model.failure {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.system(size: 12))
                        .foregroundColor(Palette.amber)
                    Text(failure)
                        .font(.system(size: 11.5))
                        .foregroundColor(Palette.amberText)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            HStack(spacing: 8) {
                Button(model.installed && !model.busy ? "Reinstall to Applications" : "Install to Applications") {
                    model.install()
                }
                .buttonStyle(PrimaryButtonStyle(enabled: !model.busy && model.sourceAvailable))
                .disabled(model.busy || !model.sourceAvailable)

                if model.installed {
                    Button("Open dCleaner") { model.openApp() }
                        .buttonStyle(SecondaryButtonStyle())
                        .disabled(model.busy)
                }
            }
            .padding(.top, 2)
        }
        .card()
    }

    private var hintCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(Palette.amber)
                Text("If macOS says dCleaner can’t be opened")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(Palette.text)
            }

            Text("Open Terminal, paste this command and press Return. Click the box to copy it.")
                .font(.system(size: 12.5))
                .foregroundColor(Palette.subtext)
                .fixedSize(horizontal: false, vertical: true)

            Button(action: { model.copyCommand() }) {
                HStack(spacing: 10) {
                    Image(systemName: "terminal.fill")
                        .font(.system(size: 13))
                        .foregroundColor(Palette.amber)
                    Text(quarantineCommand)
                        .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                        .foregroundColor(Palette.text)
                        .lineLimit(1)
                        .minimumScaleFactor(0.72)
                        .truncationMode(.middle)
                    Spacer(minLength: 6)
                    HStack(spacing: 4) {
                        Image(systemName: model.copied ? "checkmark" : "doc.on.doc")
                            .font(.system(size: 11, weight: .semibold))
                        Text(model.copied ? "Copied" : "Copy")
                            .font(.system(size: 11.5, weight: .semibold))
                    }
                    .foregroundColor(model.copied ? Palette.green : Palette.amber)
                    .padding(.horizontal, 8)
                    .frame(height: 24)
                    .background(
                        Capsule().fill(model.copied ? Palette.green.opacity(0.16) : Palette.amber.opacity(0.16))
                    )
                }
                .padding(.horizontal, 12)
                .frame(height: 46)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(model.copied ? Palette.green.opacity(0.08) : Palette.amber.opacity(0.08))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(
                            model.copied ? Palette.green.opacity(0.6) : Palette.amber.opacity(0.42),
                            lineWidth: 1
                        )
                )
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { inside in
                if inside {
                    NSCursor.pointingHand.push()
                } else {
                    NSCursor.pop()
                }
            }
        }
        .card(fill: Palette.amber.opacity(0.07), stroke: Palette.amber.opacity(0.28))
    }

    private var footer: some View {
        HStack(spacing: 6) {
            Image(systemName: "info.circle")
                .font(.system(size: 11))
                .foregroundColor(Palette.muted)
            Text("You can also drag dCleaner to Applications from the disk image window.")
                .font(.system(size: 11.5))
                .foregroundColor(Palette.muted)
            Spacer(minLength: 0)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.appearance = NSAppearance(named: .darkAqua)
        DispatchQueue.main.async {
            for window in NSApp.windows {
                window.styleMask.remove(.resizable)
                window.styleMask.remove(.miniaturizable)
                window.title = "Install dCleaner"
                window.setContentSize(NSSize(width: 520, height: 510))
                window.contentMinSize = NSSize(width: 520, height: 510)
                window.contentMaxSize = NSSize(width: 520, height: 510)
                window.center()
                window.makeKeyAndOrderFront(nil)
            }
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

@main
struct InstallerApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @StateObject private var model = InstallerModel()

    var body: some Scene {
        WindowGroup {
            ContentView(model: model)
        }
        .windowStyle(.titleBar)
        .commands {
            CommandGroup(replacing: .newItem) {}
        }
    }
}
