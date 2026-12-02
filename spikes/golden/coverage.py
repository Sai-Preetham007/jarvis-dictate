#!/usr/bin/env python3
"""Assertion-level coverage of the golden trace (W0).

Checks that the recorded run of the *unchanged* JarvisCoreChecks covers every
assertion, not just every API call:

  * every `expect(` call site in main.swift (75) has ASSERT events, line 39 (the
    replay loop) exactly 5 times, 79 in total, every one `result: true`;
  * each assertion is linked to the calls it depends on:
      - inner:   calls and property reads evaluated inside the condition,
      - context: calls since the previous assertion (the setup it checks),
      - history: every earlier call on each stateful instance it touched;
  * every assertion has at least one linked call;
  * linked calls with a known call-site line come from the same test function.

Writes <trace>.coverage.json next to the trace and exits non-zero on any gap.
Usage: coverage.py <path/to/JarvisCoreChecks/main.swift> <checks.trace.jsonl>
"""
import json
import re
import sys
from collections import Counter, defaultdict


def expect_lines(source_lines):
    out = []
    for n, text in enumerate(source_lines, start=1):
        code = text.split("//")[0]
        if re.search(r"\bexpect\(", code) and not re.match(r"\s*func expect\(", code):
            out.append(n)
    return out


def function_ranges(source_lines):
    """(start, end, name) for each `static func name(`; end is the line before the next one."""
    starts = [(n, m.group(1)) for n, text in enumerate(source_lines, start=1)
              if (m := re.search(r"static func (\w+)\(", text))]
    ranges = []
    for i, (start, name) in enumerate(starts):
        end = starts[i + 1][0] - 1 if i + 1 < len(starts) else len(source_lines)
        ranges.append((start, end, name))
    return ranges


def function_of(line, ranges):
    for start, end, name in ranges:
        if start <= line <= end:
            return name
    return None


def main():
    src_path, trace_path = sys.argv[1], sys.argv[2]
    source = open(src_path, encoding="utf-8").read().splitlines()
    sites = expect_lines(source)
    ranges = function_ranges(source)
    events = [json.loads(l) for l in open(trace_path, encoding="utf-8") if l.strip()]

    problems = []
    history = defaultdict(list)      # instance -> [seq] of every call on it so far
    asserts = []
    current = None                   # open assertion
    since_last = []                  # calls since the previous assertion ended

    for e in events:
        kind = e["kind"]
        if kind == "assert_begin":
            if current is not None:
                problems.append(f"nested assert at seq {e['seq']}")
            current = {"line": e["line"], "begin": e["seq"], "inner": [], "context": list(since_last)}
            since_last = []
        elif kind == "assert_end":
            if current is None or current["line"] != e["line"]:
                problems.append(f"unmatched assert_end at seq {e['seq']}")
                continue
            current["result"] = e["result"]
            linked = current["inner"] + current["context"]
            instances = sorted({c["instance"] for c in linked if c["instance"] is not None})
            current["instances"] = instances
            current["history"] = sorted({s for i in instances for s in history[i]})
            asserts.append(current)
            current = None
        elif kind == "call":
            entry = {"seq": e["seq"], "op": e["op"], "instance": e["instance"], "line": e["line"]}
            (current["inner"] if current is not None else since_last).append(entry)
            if e["instance"] is not None:
                history[e["instance"]].append(e["seq"])
        else:
            problems.append(f"unknown event kind {kind!r}")

    if current is not None:
        problems.append("trace ended inside an assertion")

    per_line = Counter(a["line"] for a in asserts)
    expected = {line: (5 if line == 39 else 1) for line in sites}
    if set(per_line) != set(expected):
        missing = sorted(set(expected) - set(per_line))
        extra = sorted(set(per_line) - set(expected))
        problems.append(f"expect lines without ASSERT events: {missing}; ASSERT lines not in source: {extra}")
    for line, n in expected.items():
        if per_line.get(line, 0) != n:
            problems.append(f"line {line}: {per_line.get(line, 0)} ASSERT events, expected {n}")
    if len(sites) != 75:
        problems.append(f"found {len(sites)} expect call sites in source, expected 75")
    if len(asserts) != 79:
        problems.append(f"{len(asserts)} ASSERT events, expected 79")

    report = []
    for a in asserts:
        fn = function_of(a["line"], ranges)
        if a.get("result") is not True:
            problems.append(f"line {a['line']}: assertion result {a.get('result')}")
        linked = a["inner"] + a["context"]
        if not linked:
            problems.append(f"line {a['line']}: no linked calls")
        for c in linked:
            if c["line"] is not None and function_of(c["line"], ranges) != fn:
                problems.append(f"line {a['line']} ({fn}): linked call {c['op']} at line {c['line']} "
                                f"is in {function_of(c['line'], ranges)}")
        report.append({
            "line": a["line"], "function": fn, "result": a["result"],
            "inner": [c["seq"] for c in a["inner"]],
            "context": [c["seq"] for c in a["context"]],
            "instances": a["instances"], "history": a["history"],
            "ops": sorted({c["op"] for c in linked}),
        })

    out_path = trace_path.replace(".trace.jsonl", ".coverage.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump({"source": "Sources/JarvisCoreChecks/main.swift", "expect_sites": len(sites),
                   "assert_events": len(asserts), "asserts": report}, f, indent=1)

    calls = sum(1 for e in events if e["kind"] == "call")
    print(f"coverage: {len(sites)} expect lines -> {len(asserts)} ASSERT events, "
          f"{sum(1 for a in asserts if a.get('result') is True)} true; {calls} recorded calls; "
          f"{len({i for a in asserts for i in a['instances']})} stateful instances")
    if problems:
        for p in problems:
            print("✘", p)
        sys.exit(1)
    print(f"✔ every assertion covered and linked -> {out_path}")


if __name__ == "__main__":
    main()
