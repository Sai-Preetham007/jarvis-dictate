# W1 UniFFI spike. Build order:
#   1. cargo build --release           -> rust/target/release/libuniffi_demo.a
#   2. uniffi-bindgen-swift (from .a)  -> Swift source, C header, module map
#   3. copy them into the SwiftPM targets
#   4. swift build -c release
#   5. run
# `make clean` removes generated outputs only, never sources.

RUST_DIR   := rust
LIB        := $(RUST_DIR)/target/release/libuniffi_demo.a
BINDGEN    := $(RUST_DIR)/target/release/uniffi-bindgen-swift
GEN_DIR    := build/generated
FFI_DIR    := Sources/uniffi_demoFFI
SWIFT_DIR  := Sources/UniffiDemoBindings
RUST_SRC   := $(shell find $(RUST_DIR)/uniffi_demo/src -name '*.rs') $(RUST_DIR)/uniffi_demo/Cargo.toml $(RUST_DIR)/Cargo.toml
EXE        := .build/release/UniffiDemo

.PHONY: all hello run concurrency tsan rust-test size bindings build clean

all: hello

# 1. Rust static library (rebuilt when any Rust source changes).
$(LIB): $(RUST_SRC)
	cd $(RUST_DIR) && cargo build --release -p uniffi_demo

# The generator binary, from its own crate.
$(BINDGEN): $(RUST_DIR)/bindgen/src/main.rs $(RUST_DIR)/bindgen/Cargo.toml
	cd $(RUST_DIR) && cargo build --release -p bindgen

# 2 + 3. Generate from the static library and place the files.
$(FFI_DIR)/module.modulemap $(SWIFT_DIR)/uniffi_demo.swift: $(LIB) $(BINDGEN)
	rm -rf $(GEN_DIR) && mkdir -p $(GEN_DIR) $(FFI_DIR) $(SWIFT_DIR)
	cd $(RUST_DIR) && ./target/release/uniffi-bindgen-swift \
		--swift-sources --headers --modulemap \
		--module-name uniffi_demoFFI --modulemap-filename module.modulemap \
		target/release/libuniffi_demo.a ../$(GEN_DIR)
	cp $(GEN_DIR)/uniffi_demoFFI.h $(GEN_DIR)/module.modulemap $(FFI_DIR)/
	cp $(GEN_DIR)/uniffi_demo.swift $(SWIFT_DIR)/

bindings: $(FFI_DIR)/module.modulemap $(SWIFT_DIR)/uniffi_demo.swift

# 4. Swift build (SWIFT6=1 switches the package to Swift 6 language mode).
build: bindings
	SWIFT6=$(SWIFT6) swift build -c release

# 5. Run.
hello: build
	$(EXE) hello

run: build
	$(EXE) all

concurrency: build
	$(EXE) concurrency

# The same concurrency test under Thread Sanitizer (debug build, separate build dir).
tsan: bindings
	SWIFT6=$(SWIFT6) swift build -c debug --sanitize=thread --scratch-path .build-tsan
	.build-tsan/debug/UniffiDemo concurrency

rust-test:
	cd $(RUST_DIR) && cargo test --release -p uniffi_demo

clean:
	rm -rf $(RUST_DIR)/target .build .build-tsan build $(FFI_DIR) $(SWIFT_DIR)
