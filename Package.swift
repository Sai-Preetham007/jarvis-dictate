// swift-tools-version: 6.0
import PackageDescription

// Voice-ID library (sherpa-onnx C API + onnxruntime) as a prebuilt XCFramework.
// JARVIS_LOCAL_SHERPA=1 uses the local copy from scripts/make-sherpa-xcframework.sh
// (needs `make voiceid`); otherwise SwiftPM downloads it from the GitHub release.
let sherpaOnnx: Target = Context.environment["JARVIS_LOCAL_SHERPA"] == "1"
    ? .binaryTarget(name: "SherpaOnnx", path: "Frameworks/SherpaOnnx.xcframework")
    : .binaryTarget(
        name: "SherpaOnnx",
        url: "https://github.com/Sai-Preetham007/jarvis-dictate/releases/download/v1.3.0/SherpaOnnx.xcframework.zip",
        checksum: "0000000000000000000000000000000000000000000000000000000000000000"
    )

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
        // sherpa-onnx C API (on-device speaker verification), imported as `SherpaOnnx`.
        sherpaOnnx,
        // The reusable dictation engine: audio, speech, hotkey, typing, overlay UI.
        .target(
            name: "JarvisDictation",
            dependencies: ["JarvisCore", "SherpaOnnx"],
            linkerSettings: [
                .linkedFramework("Speech"),
                .linkedFramework("AVFoundation"),
                .linkedFramework("AppKit"),
                .linkedFramework("ServiceManagement"),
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
