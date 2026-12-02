#!/usr/bin/env bash
# Packages the sherpa-onnx C API (voice ID) as SherpaOnnx.xcframework, so the
# JarvisDictation library links it as a SwiftPM binary target instead of through
# vendor/ + unsafeFlags (which SwiftPM forbids in packages used as dependencies).
#
# Variant used: (a) library-type XCFramework. One macos-arm64 slice holds the C API
# dylib (the library SwiftPM links), Headers/SherpaOnnx/ with c-api.h and a
# module.modulemap (module SherpaOnnx), and libonnxruntime.dylib shipped beside it.
# Variant (b), each dylib wrapped as a .framework, wasn't needed. Both dylibs keep
# their upstream @rpath install names and signatures; the app bundles them in
# Contents/Frameworks.
#
# Built by hand because the Command Line Tools have no `xcodebuild -create-xcframework`.
# Inputs: vendor/sherpa (make voiceid). Outputs:
#   Frameworks/SherpaOnnx.xcframework     used when JARVIS_LOCAL_SHERPA=1
#   build/SherpaOnnx.xcframework.zip      uploaded to the GitHub release
# and prints the zip's checksum for Package.swift.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/vendor/sherpa"
C_API="$SRC/lib/libsherpa-onnx-c-api.dylib"
ORT="$SRC/lib/libonnxruntime.dylib"
HEADER="$SRC/include/sherpa-onnx/c-api/c-api.h"

for f in "$C_API" "$ORT" "$HEADER"; do
  [ -f "$f" ] || { echo "Missing $f (run: make voiceid)" >&2; exit 1; }
done

OUT="$ROOT/Frameworks/SherpaOnnx.xcframework"
ZIP="$ROOT/build/SherpaOnnx.xcframework.zip"
SLICE="$OUT/macos-arm64"

rm -rf "$OUT" "$ZIP"
# Headers sit in Headers/SherpaOnnx/: SwiftPM copies the Headers/ contents into the
# shared build include/ folder, where a top-level module.modulemap would clash with
# any other library XCFramework's. Clang finds include/SherpaOnnx/module.modulemap.
mkdir -p "$SLICE/Headers/SherpaOnnx" "$ROOT/build"

cp "$C_API" "$ORT" "$SLICE/"
cp "$HEADER" "$SLICE/Headers/SherpaOnnx/c-api.h"
cat > "$SLICE/Headers/SherpaOnnx/module.modulemap" <<'EOF'
module SherpaOnnx {
    header "c-api.h"
    export *
}
EOF

cat > "$OUT/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AvailableLibraries</key>
	<array>
		<dict>
			<key>BinaryPath</key>
			<string>libsherpa-onnx-c-api.dylib</string>
			<key>HeadersPath</key>
			<string>Headers</string>
			<key>LibraryIdentifier</key>
			<string>macos-arm64</string>
			<key>LibraryPath</key>
			<string>libsherpa-onnx-c-api.dylib</string>
			<key>SupportedArchitectures</key>
			<array>
				<string>arm64</string>
			</array>
			<key>SupportedPlatform</key>
			<string>macos</string>
		</dict>
	</array>
	<key>CFBundlePackageType</key>
	<string>XFWK</string>
	<key>XCFrameworkFormatVersion</key>
	<string>1.0</string>
</dict>
</plist>
EOF
plutil -lint "$OUT/Info.plist" >/dev/null

# --norsrc: leave extended attributes (com.apple.provenance can't be removed) out of
# the zip, so its only root entry is SherpaOnnx.xcframework/ (no __MACOSX/ tree).
(cd "$ROOT/Frameworks" && ditto -c -k --norsrc --keepParent SherpaOnnx.xcframework "$ZIP")

echo "Wrote $OUT"
echo "Wrote $ZIP"
echo "checksum: $(cd "$ROOT" && swift package compute-checksum "$ZIP")"
