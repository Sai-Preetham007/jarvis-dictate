# W4 sherpa-onnx C-library compatibility smoke test.
#
#   make            build build/compat (fetches pinned cJSON first)
#   make compare    run the C and Python harnesses on every bench/configs/*.json
#                   and compare effective configs, PCM identity and results
#   make clean      remove build outputs and the fetched cJSON (never sources)
#
# Links the sherpa-onnx 2.0.3 C library already in ../../vendor/ (read only;
# fetched by the Jarvis `make voiceid`). Nothing outside this folder, bench/ and
# build outputs is written.

# The repo path may contain spaces ("Personal Projects"): computed by the shell and
# always quoted below.
ROOT      := $(shell cd ../.. && pwd)
SHERPA    := $(ROOT)/vendor/sherpa
CJSON_TAG := v1.7.18
CJSON_URL := https://raw.githubusercontent.com/DaveGamble/cJSON/$(CJSON_TAG)
CJSON_C_SHA := 75c51de8fa40ac9d7a99319c6330719bd692eb81c0a869265f3d4c682533f9b9
CJSON_H_SHA := 0578cc29132912edbc88f83207a8fc76e5db3db0605497e909a9384ef3cc474b

# W5 frozen runtime: the sherpa-onnx C API + ONNX Runtime from the sherpa-onnx-core
# wheel, compiled against the wheel's own header and linked by rpath (no DYLD_*).
WHEEL_PKG := $(shell "$(ROOT)/bench/.venv/bin/python" -c "import sherpa_onnx, os; print(os.path.dirname(sherpa_onnx.__file__))" 2>/dev/null)

.PHONY: all compare compare-wheel-libs compare-canonical clean

all: build/compat

third_party/cJSON.c:
	mkdir -p third_party
	curl -fsSL -o $@ $(CJSON_URL)/cJSON.c
	echo "$(CJSON_C_SHA)  $@" | shasum -a 256 -c -

third_party/cJSON.h:
	mkdir -p third_party
	curl -fsSL -o $@ $(CJSON_URL)/cJSON.h
	echo "$(CJSON_H_SHA)  $@" | shasum -a 256 -c -

build/compat: compat.c third_party/cJSON.c third_party/cJSON.h
	@test -f "$(SHERPA)/lib/libsherpa-onnx-c-api.dylib" || { echo "vendor/sherpa missing: run 'make voiceid' in the repo root"; exit 1; }
	mkdir -p build
	clang -O2 -std=c11 -Wall -Wextra -Ithird_party -I"$(SHERPA)/include" \
		compat.c third_party/cJSON.c -o $@ \
		-L"$(SHERPA)/lib" -lsherpa-onnx-c-api -Wl,-rpath,"$(SHERPA)/lib"

build/compat-canonical: compat.c third_party/cJSON.c third_party/cJSON.h
	@test -f "$(WHEEL_PKG)/lib/libsherpa-onnx-c-api.dylib" || { echo "bench/.venv with sherpa-onnx 2.0.3 missing (see bench/README.md)"; exit 1; }
	mkdir -p build
	clang -O2 -std=c11 -Wall -Wextra -Ithird_party -I"$(WHEEL_PKG)/include" \
		compat.c third_party/cJSON.c -o $@ \
		-L"$(WHEEL_PKG)/lib" -lsherpa-onnx-c-api -Wl,-rpath,"$(WHEEL_PKG)/lib"

compare: build/compat
	"$(ROOT)/bench/.venv/bin/python" compare.py

# Same comparison, with the C program loading the sherpa-onnx C API and ONNX
# Runtime bundled in the sherpa-onnx-core wheel (the binaries Python uses).
compare-wheel-libs: build/compat
	"$(ROOT)/bench/.venv/bin/python" compare.py --c-libs wheel

# W5 preflight: C and Python both on the frozen runtime, loaded images verified.
compare-canonical: build/compat-canonical
	"$(ROOT)/bench/.venv/bin/python" "$(ROOT)/bench/tools/freeze_runtime.py" verify
	"$(ROOT)/bench/.venv/bin/python" compare.py --c-libs canonical

clean:
	rm -rf build third_party
