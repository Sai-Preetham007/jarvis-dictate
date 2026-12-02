// W1 UniFFI spike driver. Subcommands:
//   hello        Milestone 1: call one Rust function.
//   shapes       Every value shape the real core will use, plus error mapping.
//   concurrency  One shared Router: 8 readers + 1 writer, no torn state, freed once.
import Foundation
import UniffiDemoBindings

/// Thread-safe pass/fail counters (also used from many threads at once).
final class Tally: @unchecked Sendable {
    private let lock = NSLock()
    private var passes = 0
    private var failures: [String] = []

    func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        lock.lock(); defer { lock.unlock() }
        if ok { passes += 1 } else if failures.count < 20 { failures.append(what()) } else { failures.append("") }
    }

    func report(_ name: String) -> Bool {
        lock.lock(); defer { lock.unlock() }
        for f in failures where !f.isEmpty { print("✘ \(f)") }
        print(failures.isEmpty ? "✔ \(name): all \(passes) checks passed" : "✘ \(name): \(failures.count) failed, \(passes) passed")
        return failures.isEmpty
    }
}

/// A flag one thread sets and others read.
final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    var isSet: Bool { lock.lock(); defer { lock.unlock() }; return value }
    func set() { lock.lock(); value = true; lock.unlock() }
}

/// A counter one thread increments and another reads.
final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    var value: Int { lock.lock(); defer { lock.unlock() }; return count }
    func increment() { lock.lock(); count += 1; lock.unlock() }
}

func request(_ text: String) -> CommandRequest {
    CommandRequest(transcript: text, source: .hotkey, voiceVerified: false)
}

func shapes() -> Bool {
    let t = Tally()
    // String result
    t.check(coreVersion() == "uniffi_demo 0.1.0", "coreVersion")
    // Record in, String out
    let r = CommandRequest(transcript: "open Chrome", source: .wakeWord, voiceVerified: true)
    t.check(describe(request: r) == "\"open Chrome\" via WakeWord, voice verified: true", "describe: \(describe(request: r))")
    // Vec<String>
    t.check(splitWords(text: "open  VS Code") == ["open", "VS", "Code"], "splitWords")
    // Option<u8>
    t.check(trailingNumber(text: "volume 30") == 30, "trailingNumber some")
    t.check(trailingNumber(text: "volume up") == nil, "trailingNumber none")
    // Result -> throws
    t.check((try? parseVolume(level: 50)) == 50, "parseVolume ok")
    do {
        _ = try parseVolume(level: 500)
        t.check(false, "parseVolume(500) should throw")
    } catch CoreError.VolumeOutOfRange(let level) {
        t.check(level == 500, "thrown level \(level)")
    } catch {
        t.check(false, "wrong error type: \(error)")
    }
    // Object + enum carrying data
    let router = Router(apps: ["Chrome", "Spotify"])
    t.check((try? router.resolve(request: request("open chrome"))) == .openApp(name: "Chrome"), "resolve openApp")
    t.check((try? router.resolve(request: request("volume 40"))) == .setVolume(level: 40), "resolve setVolume")
    t.check((try? router.resolve(request: request("make coffee"))) == .unknown, "resolve unknown")
    do {
        _ = try router.resolve(request: request("   "))
        t.check(false, "empty transcript should throw")
    } catch CoreError.EmptyTranscript {
        t.check(true, "")
    } catch {
        t.check(false, "wrong error type: \(error)")
    }
    return t.report("shapes")
}

/// One shared Router across threads. Even generations hold list A (3 apps), odd
/// ones list B (4 apps); every answer must come from one whole snapshot.
func concurrency() -> Bool {
    let t = Tally()
    let listA = ["Chrome", "Spotify", "Notion"]
    let listB = ["Safari", "Slack", "Zoom", "Terminal"]
    let names = ["Chrome", "Safari", "Spotify", "Slack", "Zoom", "Notion", "Terminal"]
    let readers = 8, callsPerReader = 10_000

    do {
        let router = Router(apps: listA)
        t.check(liveRouterCount() == 1, "live routers after create: \(liveRouterCount())")
        let stop = Flag()
        let writerDone = DispatchSemaphore(value: 0)
        let swaps = Counter()

        let writer = Thread {
            var useB = true
            while !stop.isSet {
                router.setApps(apps: useB ? listB : listA)
                useB.toggle()
                swaps.increment()
            }
            writerDone.signal()
        }
        writer.start()

        let readersDone = DispatchGroup()
        readersDone.enter()
        DispatchQueue.global().async {
            DispatchQueue.concurrentPerform(iterations: readers) { i in
                for n in 0..<callsPerReader {
                    let name = names[(i + n) % names.count]
                    guard let res = try? router.resolveTraced(request: request("open \(name)")) else {
                        t.check(false, "resolveTraced threw"); continue
                    }
                    let list = res.generation % 2 == 0 ? listA : listB
                    t.check(Int(res.appCount) == list.count, "torn state: gen \(res.generation) count \(res.appCount)")
                    let expected: JarvisAction = list.contains(name) ? .openApp(name: name) : .unknown
                    t.check(res.action == expected, "answer not from one snapshot: \(res)")
                    let apps = router.apps()
                    t.check(apps == listA || apps == listB, "mixed list: \(apps)")
                }
            }
            readersDone.leave()
        }

        // Deadlock guard: 8 x 10,000 calls must finish well inside 60 s.
        let finished = readersDone.wait(timeout: .now() + 60)
        t.check(finished == .success, "readers did not finish within 60 s (deadlock?)")
        stop.set()
        t.check(writerDone.wait(timeout: .now() + 10) == .success, "writer did not stop")
        print("  \(readers) readers × \(callsPerReader) calls, writer swapped the list \(swaps.value) times")
        t.check(swaps.value > 0, "writer never swapped (test proves nothing)")
    }
    // The Router went out of scope above. The writer thread and the dispatch block
    // drop their captured references as they finish, so allow up to 2 s. Exactly 0
    // proves it was freed exactly once: a double free would wrap the u64 counter.
    let deadline = Date().addingTimeInterval(2)
    while liveRouterCount() != 0 && Date() < deadline { usleep(1_000) }
    t.check(liveRouterCount() == 0, "live routers after release: \(liveRouterCount())")
    return t.report("concurrency")
}

let command = CommandLine.arguments.dropFirst().first ?? "hello"
var ok = true
switch command {
case "hello":
    print("Rust says: \(coreVersion())")
case "shapes":
    ok = shapes()
case "concurrency":
    ok = concurrency()
case "all":
    print("Rust says: \(coreVersion())")
    ok = shapes() && concurrency()
default:
    print("unknown command: \(command)")
    ok = false
}
exit(ok ? 0 : 1)
