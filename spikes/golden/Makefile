# W0 golden reference: record the unchanged Jarvis 1.1 logic running its own tests.
#
#   1. Sources/JarvisCore/*.swift (unchanged)  -> module JarvisCoreReal
#   2. StandIn/*.swift                          -> recording module named JarvisCore
#   3. derived copy of JarvisCoreChecks/main.swift (one line renamed, checked by diff)
#      + RecorderExpect.swift                   -> checks executable
#   4. run it: must still print "all 79 checks passed"; writes checks.trace.jsonl
#   5. coverage.py: 75 expect lines -> 79 ASSERT events, all true, calls linked
#
# Nothing outside spikes/golden/ and core/jarvis-core/tests/golden/ is written.

ROOT     := ../..
REAL_SRC := $(wildcard $(ROOT)/Sources/JarvisCore/*.swift)
CHECKS   := $(ROOT)/Sources/JarvisCoreChecks/main.swift
B        := build
OUT      := $(ROOT)/core/jarvis-core/tests/golden
SWIFTC   := swiftc -swift-version 5 -O

.PHONY: trace checks extra coverage clean

trace: checks extra

$(B)/libJarvisCoreReal.a: $(REAL_SRC)
	mkdir -p $(B)
	$(SWIFTC) -parse-as-library -emit-library -static -module-name JarvisCoreReal \
		-emit-module -emit-module-path $(B)/JarvisCoreReal.swiftmodule -o $@ $(REAL_SRC)

$(B)/libJarvisCore.a: $(wildcard StandIn/*.swift) $(B)/libJarvisCoreReal.a
	$(SWIFTC) -parse-as-library -emit-library -static -module-name JarvisCore -I $(B) \
		-emit-module -emit-module-path $(B)/JarvisCore.swiftmodule -o $@ $(wildcard StandIn/*.swift)

# The derived copy: only `func expect(` renamed. Fails unless exactly that one
# line differs from the original.
$(B)/derived/main.swift: $(CHECKS)
	mkdir -p $(B)/derived
	sed 's/^func expect(/func __originalExpect(/' $(CHECKS) > $@
	test "$$(diff $(CHECKS) $@ | grep -c '^[<>]')" = 2
	diff $(CHECKS) $@ | grep -q '^> func __originalExpect(_ ok: @autoclosure () -> Bool, _ line: UInt = #line) {$$'

$(B)/checks: $(B)/derived/main.swift RecorderExpect.swift $(B)/libJarvisCore.a
	$(SWIFTC) -I $(B) -L $(B) -lJarvisCore -lJarvisCoreReal -o $@ $(B)/derived/main.swift RecorderExpect.swift

checks: $(B)/checks
	mkdir -p $(OUT)
	JARVIS_TRACE=$(OUT)/checks.trace.jsonl ./$(B)/checks | tee $(B)/checks-output.txt
	grep -q "all 79 checks passed" $(B)/checks-output.txt
	python3 coverage.py $(CHECKS) $(OUT)/checks.trace.jsonl

$(B)/extra: $(wildcard Extra/*.swift) $(B)/libJarvisCore.a
	$(SWIFTC) -I $(B) -L $(B) -lJarvisCore -lJarvisCoreReal -o $@ $(wildcard Extra/*.swift)

extra: $(B)/extra
	mkdir -p $(OUT)
	JARVIS_TRACE=$(OUT)/extra.trace.jsonl ./$(B)/extra

coverage:
	python3 coverage.py $(CHECKS) $(OUT)/checks.trace.jsonl

clean:
	rm -rf $(B)
