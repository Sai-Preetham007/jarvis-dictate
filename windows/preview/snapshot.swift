// Renders a page of windows/ui to a PNG with WebKit, for looking at the UI on a Mac:
//   swift preview/snapshot.swift <file:///…/page.html?demo> <out.png> <width> <height>
// The Windows app uses WebView2 (Chromium); CI renders the same pages with headless Edge.
import AppKit
import WebKit

let args = CommandLine.arguments
guard args.count == 5, let url = URL(string: args[1]), let w = Double(args[3]), let h = Double(args[4]) else {
    FileHandle.standardError.write("usage: snapshot.swift <url> <out.png> <width> <height>\n".data(using: .utf8)!)
    exit(2)
}
let out = URL(fileURLWithPath: args[2])

final class Loader: NSObject, WKNavigationDelegate {
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // Let fonts and scripts settle.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
            let config = WKSnapshotConfiguration()
            webView.takeSnapshot(with: config) { image, error in
                guard let image, let tiff = image.tiffRepresentation,
                      let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) else {
                    FileHandle.standardError.write("snapshot failed: \(String(describing: error))\n".data(using: .utf8)!)
                    exit(1)
                }
                try! png.write(to: out)
                exit(0)
            }
        }
    }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        FileHandle.standardError.write("load failed: \(error)\n".data(using: .utf8)!); exit(1)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let frame = NSRect(x: 0, y: 0, width: w, height: h)
let window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
// Animations don't advance in an off-screen window: switch transitions off so state set by the
// page's scripts (checkboxes) is drawn in its final form.
let config = WKWebViewConfiguration()
config.userContentController.addUserScript(WKUserScript(
    source: "const s = document.createElement('style'); s.textContent = '*, *::after { transition: none !important; animation: none !important; }'; document.documentElement.appendChild(s);",
    injectionTime: .atDocumentEnd, forMainFrameOnly: true))
let web = WKWebView(frame: frame, configuration: config)
window.contentView = web
let loader = Loader()
web.navigationDelegate = loader
web.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
DispatchQueue.main.asyncAfter(deadline: .now() + 15) { FileHandle.standardError.write("timeout\n".data(using: .utf8)!); exit(1) }
app.run()
