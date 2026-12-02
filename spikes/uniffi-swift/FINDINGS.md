# W1 findings: Rust → Swift with UniFFI

**Status: gate passed.**

- **Date:** 2026-11-30
- **Machine:** Apple silicon Mac, macOS 26, **Command Line Tools only (no Xcode)**
- **Toolchain:** Swift 6.4.2, Rust 1.99.0, **UniFFI 0.33.0** (pinned with `=0.33.0`)

Everything below was run in this folder; nothing in the Jarvis app was changed.

## Results

| Check | Result |
|---|---|
| Milestone 1: standalone Swift package calls one Rust function | ✔ `Rust says: uniffi_demo 0.1.0` |
| Every value shape (String, record, enum with and without data, `Vec<String>`, `Option<u8>`, object) | ✔ 11/11 |
| `Result<_, CoreError>` arrives as a Swift `throws`, and is caught by type and case | ✔ |
| One **shared** `Router`: 8 readers × 10,000 calls + 1 writer swapping the list ~100,000 times | ✔ 240,005/240,005, no torn state, no deadlock (60 s guard) |
| Object freed exactly once after Swift releases it (live counter back to 0, never wrapped) | ✔ |
| Same concurrency test under Thread Sanitizer (`swift build --sanitize=thread`, works with Command Line Tools) | ✔ no races reported |
| Rust-side test of the same read/write mix (`cargo test`) | ✔ |
| Swift language mode v5 (Jarvis today) | ✔ no warnings |
| Swift language mode **v6** | ✔ **generated bindings compile with zero warnings** |
| Static linking: `otool -L` on the release binary | ✔ only system libraries; no Rust dylib |
| `make clean && make run` regenerates everything from sources | ✔ |
| Fresh clone of the committed sources builds and passes | ✔ (commit `28187c5`, see `fresh-clone.txt`) |

## The exact integration path

### 1. Rust library
- **Crate type:** `crate-type = ["staticlib"]` → `target/release/lib<name>.a`.
- **The generator lives in a separate crate** (`rust/bindgen`, `uniffi = { features = ["cli"] }`, `fn main() { uniffi::uniffi_bindgen_swift() }`). This keeps clap, cargo_metadata and the bindgen out of the static library. Both crates share one pinned version through `[workspace.dependencies]`.
- **Extra link flags:** `cargo rustc --lib --release -- --print native-static-libs` gives `-lSystem -lc -lm`. All three are part of libSystem, which Swift links anyway, so **no extra flags are needed** beyond the library path and name.

### 2. Generating the bindings: `uniffi-bindgen-swift` reads the `.a` directly
```bash
cd rust && ./target/release/uniffi-bindgen-swift \
  --swift-sources --headers --modulemap \
  --module-name <name>FFI --modulemap-filename module.modulemap \
  target/release/lib<name>.a <out-dir>
```
- **No cdylib is needed.** Library mode reads the static library.
- **Files generated:**
  - `<name>.swift`: the Swift API. It does `#if canImport(<name>FFI) import <name>FFI`.
  - `<name>FFI.h`: the C declarations of the FFI functions.
  - `module.modulemap`: `module <name>FFI { header "<name>FFI.h" export * use "Darwin" … }`.
- **Must stay matched to the library:** the Swift file checks API checksums against the library at first use (`uniffi_<name>_checksum_*`), and a mismatch is a fatal error.

### 3. SwiftPM target type: option 1 (`.systemLibrary`) works
Options 2 (a C `.target`) and 3 (a hand-built xcframework) were **not needed**. Option 1 is also the same pattern Jarvis already uses for sherpa-onnx (`CSherpaOnnx`).

```swift
let rustLibDir = Context.packageDirectory + "/<path>/target/release"
targets: [
    // generated <name>FFI.h + module.modulemap
    .systemLibrary(name: "<name>FFI", path: "Sources/<name>FFI"),
    // generated <name>.swift; links the static library
    .target(
        name: "<Name>Bindings",
        dependencies: ["<name>FFI"],
        path: "Sources/<Name>Bindings",
        linkerSettings: [.unsafeFlags(["-L", rustLibDir]), .linkedLibrary("<name>")]
    ),
    .executableTarget(name: "...", dependencies: ["<Name>Bindings"]),
]
```
- **The system-library target's name must equal `--module-name`** (`<name>FFI`), because the generated Swift imports that module.
- **Link flags go on the bindings target,** since system-library targets can't carry `linkerSettings`. The generated module map has no `link` line.
- **`unsafeFlags`** is allowed because Jarvis is the root package, as it is for sherpa today.

### 4. Build order (scripted in `Makefile`)
1. `cargo build --release -p <lib>` (rebuilt when any `.rs` or `Cargo.toml` changes)
2. `cargo build --release -p bindgen` (the generator)
3. `uniffi-bindgen-swift … lib<name>.a build/generated`
4. copy the header and module map → `Sources/<name>FFI/`; the Swift file → `Sources/<Name>Bindings/`
5. `swift build -c release`
6. run

`make clean` removes only generated outputs: `rust/target`, `.build`, `.build-tsan`, `build`, and the two generated Sources folders.

### 5. Generated bindings: regenerate, don't commit
They're git-ignored and rebuilt by `make`, because:
- **They must match the library exactly** (the checksum check above). Committed copies would go stale silently and crash at launch.
- **Generating them is fast** (under a second).
- **Same convention as `vendor/`:** a fresh clone runs `make` first, as Jarvis already does with `make voiceid`.

### 6. Ownership and locking of shared objects (the rule for the real core)
- **Ownership:** UniFFI holds every object as `Arc<T>`, so exported objects must be `Send + Sync`, and every method takes `&self`.
- **State:** an immutable snapshot behind `RwLock<Arc<Snapshot>>`.
  - **Readers** clone the `Arc` under a short read lock and then work without any lock.
  - **Writers** build a whole new snapshot and swap it in under the write lock.
  - **No lock is held while calling back into Swift.**
  - **A poisoned lock** (a panic during a swap) still holds a complete snapshot, so it keeps being served (`unwrap_or_else(|e| e.into_inner())`).
- **Swift side:** the generated classes are `open class …: @unchecked Sendable`, and their protocols are `Sendable`. One instance can safely be shared across threads and Swift concurrency.

### 7. Size
The release binary is **720 KB**, against **52 KB** for a plain Swift "hello" built the same way. So the Rust standard library, UniFFI and the bindings add about **670 KB**. The 19 MB `.a` is mostly stripped out at link time.

## Notes for the real integration
- **Error naming:** cases of a UniFFI **error** come out **PascalCase** (`CoreError.VolumeOutOfRange(level:)`), while ordinary enums are **lowerCamelCase** (`JarvisAction.openApp(name:)`). Swift code must follow the generated names.
- **Thread Sanitizer** instruments the Swift side only. Rust's thread safety rests on its type system (`Send + Sync`, no `unsafe` in our code) plus the Rust thread test.
- **`ld: warning: search path … not found`** messages come from the Command Line Tools environment. The existing Jarvis build prints them too, and they're harmless.
- **`JarvisCoreChecks`:** if it ever imports the Rust bindings, it needs the same linker settings. Today it doesn't.

## Fresh-clone test
After this folder was committed on branch `phase0`:
```bash
git clone --branch phase0 <repo> "$TMPDIR/jarvis-fresh" && make -C "$TMPDIR/jarvis-fresh/spikes/uniffi-swift" run
```
**Result: ✔.** The clone holds only the committed sources: no `target/`, no `.build/`, no generated bindings. `make run` rebuilt the Rust library, generated the bindings, built the Swift package and passed all checks (shapes 11/11, concurrency 240,005/240,005). The output is in [`fresh-clone.txt`](fresh-clone.txt).

## Gate decision
**W1 passes, so W2 (the Rust port) may start.** The integration path to reuse is in sections 1–6 above: a static library, `uniffi-bindgen-swift` reading it directly, a `.systemLibrary` target, and bindings regenerated rather than committed.
