# UniFFI spike (Phase 0, W1)

A standalone Rust library called from a standalone Swift package, built with Command Line Tools only. It proves the exact way the Jarvis Rust core will be linked into the Mac app. It isn't connected to the Jarvis package, and nothing here performs system actions.

```bash
make hello          # Milestone 1: Swift calls one Rust function
make run            # value shapes + error mapping + shared-object concurrency (Swift 5 mode)
make run SWIFT6=1   # the same in Swift 6 language mode
make concurrency    # just the shared-Router test
make tsan           # the shared-Router test under Thread Sanitizer
make rust-test      # Rust-side tests
make clean          # remove generated outputs only (never sources)
```

The results, the exact integration path, and notes for the real app are in [FINDINGS.md](FINDINGS.md).
