// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Jarvis",
    platforms: [.macOS("26.0")],
    products: [
        .library(name: "JarvisDictation", targets: ["JarvisDictation", "JarvisCore"]),
        .library(name: "JarvisCore", targets: ["JarvisCore"]),
        .executable(name: "JarvisDictate", targets: ["JarvisDictateApp"]),
    ],
    targets: [
        // Pure logic (text diffing, transcript assembly, hotkey gesture, wake/stop
        // phrases, voice matching): unit checked by `make test`.
        .target(name: "JarvisCore"),
        // sherpa-onnx C API (on-device speaker verification). Run `make voiceid` first.
        .systemLibrary(name: "CSherpaOnnx", path: "Sources/CSherpaOnnx"),
        // The reusable dictation engine: audio, speech, hotkey, typing, overlay UI.
        .target(
            name: "JarvisDictation",
            dependencies: ["JarvisCore", "CSherpaOnnx"],
            linkerSettings: [
                .linkedFramework("Speech"),
                .linkedFramework("AVFoundation"),
                .linkedFramework("AppKit"),
                .linkedFramework("ServiceManagement"),
                .unsafeFlags([
                    "-L\(Context.packageDirectory)/vendor/sherpa/lib",
                ]),
            ]
        ),
        // The Jarvis Dictate menu-bar app: a thin shell over the engine.
        .executableTarget(
            name: "JarvisDictateApp",
            dependencies: ["JarvisDictation"],
            linkerSettings: [
                .unsafeFlags([
                    // Bundled app: dylibs live in JarvisDictate.app/Contents/Frameworks.
                    "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks",
                ]),
            ]
        ),
        // Unit checks for JarvisCore as a plain executable (`make test`), so they run
        // with just the Command Line Tools: no Xcode or test-framework macros needed.
        .executableTarget(name: "JarvisCoreChecks", dependencies: ["JarvisCore"]),
    ],
    swiftLanguageModes: [.v5]
)
