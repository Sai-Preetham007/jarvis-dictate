APP        := build/JarvisDictate.app
BUNDLE_ID  := com.jarvis.dictation
CERT_NAME  := Jarvis Local Signing
# Use the stable local certificate if it exists (keeps macOS permissions across
# rebuilds); otherwise fall back to ad-hoc signing.
SIGN_ID    := $(shell security find-certificate -c "$(CERT_NAME)" >/dev/null 2>&1 && echo "$(CERT_NAME)" || echo "-")

VOICE_MODEL := vendor/models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx

# Voice-ID library: the SwiftPM binary target SherpaOnnx (an XCFramework holding the
# sherpa-onnx C API dylib and the onnxruntime dylib it loads). JARVIS_LOCAL_SHERPA=1
# builds it from vendor/ with scripts/make-sherpa-xcframework.sh; otherwise SwiftPM
# downloads it from the GitHub release into .build/artifacts.
ifeq ($(JARVIS_LOCAL_SHERPA),1)
SHERPA_XCFRAMEWORK := Frameworks/SherpaOnnx.xcframework
SHERPA_LOCAL       := $(SHERPA_XCFRAMEWORK)
else
SHERPA_XCFRAMEWORK := .build/artifacts/*/SherpaOnnx/SherpaOnnx.xcframework
SHERPA_LOCAL       :=
endif

.PHONY: win-check fetch-engine build app test run install uninstall cert clean voiceid icon dmg site

build: app

# One-time download of the on-device voice-ID library + model ("only my voice").
voiceid:
	@test -f $(VOICE_MODEL) -a -f vendor/sherpa/lib/libsherpa-onnx-c-api.dylib || ./scripts/fetch-voiceid.sh

# Local XCFramework (JARVIS_LOCAL_SHERPA=1), packaged from vendor/.
Frameworks/SherpaOnnx.xcframework: | voiceid
	./scripts/make-sherpa-xcframework.sh

app: voiceid $(SHERPA_LOCAL)
	swift build -c release --product JarvisDictate
	rm -rf $(APP)
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources $(APP)/Contents/Frameworks
	cp .build/release/JarvisDictate $(APP)/Contents/MacOS/JarvisDictate
	cp Resources/Info.plist $(APP)/Contents/Info.plist
	cp $(VOICE_MODEL) $(APP)/Contents/Resources/voiceid.onnx
	cp Resources/AppIcon.icns $(APP)/Contents/Resources/AppIcon.icns
	cp Resources/LogoLoop.webp $(APP)/Contents/Resources/LogoLoop.webp
	cp $(SHERPA_XCFRAMEWORK)/macos-arm64/libsherpa-onnx-c-api.dylib $(SHERPA_XCFRAMEWORK)/macos-arm64/libonnxruntime.dylib $(APP)/Contents/Frameworks/
	codesign --force --sign "$(SIGN_ID)" $(APP)/Contents/Frameworks/*.dylib
	codesign --force --sign "$(SIGN_ID)" --identifier $(BUNDLE_ID) $(APP)
	@echo "Built $(APP) (signed with: $(SIGN_ID))"

# Rebuild the app + website icons from the Violet logo video (make icon VIDEO=path.mp4).
icon:
	python3 scripts/make-icon-from-video.py "$(or $(VIDEO),$(HOME)/Desktop/Jarvis Logo/Jarvis Logo Violet.mp4)"

# Release installer: build/JarvisDictate.dmg (app + Applications shortcut + install notes).
dmg: app
	rm -rf build/dmg build/JarvisDictate.dmg
	mkdir -p build/dmg
	cp -R $(APP) "build/dmg/Jarvis Dictate.app"
	ln -s /Applications build/dmg/Applications
	cp "Resources/dmg/How to open Jarvis.txt" build/dmg/
	hdiutil create -volname "Jarvis Dictate" -srcfolder build/dmg -ov -format UDZO build/JarvisDictate.dmg
	@shasum -a 256 build/JarvisDictate.dmg

# Website (website/page.html) → docs/ for GitHub Pages.
site:
	python3 scripts/build-site.py

test: $(SHERPA_LOCAL)
	swift run JarvisCoreChecks
	cargo test --manifest-path core/Cargo.toml

# Type-check the Rust core for Windows from the Mac (needs: rustup target add
# x86_64-pc-windows-msvc; cargo install cargo-xwin).
win-check:
	cd core && cargo xwin check --target x86_64-pc-windows-msvc --all-targets

# Speech engine (jarvis-engine): the pinned sherpa-onnx 2.0.3 binaries for this platform
# and the models, both hash-checked, into vendor/ (or $JARVIS_VENDOR_DIR).
fetch-engine:
	python3 -I scripts/fetch-sherpa.py
	python3 -I scripts/fetch-models.py

run: app
	-pkill -x JarvisDictate
	open $(APP)

# Jarvis Dictate replaces the old "Jarvis.app" (same bundle ID, so permissions carry over).
install: app
	-pkill -x JarvisDictate
	-pkill -x Jarvis
	rm -rf /Applications/Jarvis.app "/Applications/Jarvis Dictate.app"
	cp -R $(APP) "/Applications/Jarvis Dictate.app"
	open "/Applications/Jarvis Dictate.app"
	@echo "Installed to /Applications/Jarvis Dictate.app"

uninstall:
	-pkill -x JarvisDictate
	-pkill -x Jarvis
	rm -rf /Applications/Jarvis.app "/Applications/Jarvis Dictate.app"
	tccutil reset All $(BUNDLE_ID) || true

cert:
	./scripts/make-cert.sh "$(CERT_NAME)"

clean:
	rm -rf .build build
