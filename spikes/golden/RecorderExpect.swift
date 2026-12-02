// Supplies `expect` for the derived copy of Sources/JarvisCoreChecks/main.swift,
// whose own `expect` is renamed `__originalExpect` (the only change). Same
// signature and same pass/fail counting and failure message as the original, plus
// ASSERT_BEGIN / ASSERT_END records around the evaluated condition.
import JarvisCore

func expect(_ ok: @autoclosure () -> Bool, _ line: UInt = #line) {
    __JarvisTrace.assertBegin(line: line)
    let result = ok()
    __JarvisTrace.assertEnd(line: line, result: result)
    if result { passes += 1 } else { failures += 1; print("✘ check failed at JarvisCoreChecks/main.swift:\(line)") }
}
