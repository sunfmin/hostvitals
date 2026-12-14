# hostvitals

A read-only macOS agent CLI for host and process observations: the one observer a Mac's other programs call instead of measuring the host themselves. Start with `hostvitals --help`, then `hostvitals doctor`, which inventories what can be observed here; `hostvitals help all` opens the complete manual.

- `hostvitals now --seconds 3 --top 10` judges and measures host CPU, memory, disk, network and energy, every user's Processes, responsible App totals, mounted local volumes and Rankings in one Window, with Findings first. `hostvitals now --help` derives the Findings' thresholds from the same code and documents every field.
- `hostvitals process <pid>` observes one Process. `hostvitals process --help` documents every key, observation limit and privilege rule.
- `hostvitals memory <pid>` explains one Process's Footprint and memory regions. `hostvitals memory --help` documents every output key and the size ranking.
- `hostvitals profile <pid>` samples one Process's call stacks and keeps the report. `hostvitals profile --help` documents every JSON key, ranking semantics, partial results and collection limits.

Install on macOS arm64 or x86_64:

```sh
brew install sunfmin/tap/hostvitals
```

For an AI agent, install the skill that points to the tool's help:

```sh
npx skills add sunfmin/hostvitals
```

Some measurements need root and are skipped without it. hostvitals never runs `sudo` itself; `hostvitals doctor` reports the observation capabilities here and the fixes for anything missing.

Build locally with `cargo build --locked -p hostvitals` on macOS arm64 or x86_64; install nextest with `brew install cargo-nextest`. `./gate.sh` is the same gate locally and in CI, and lists its steps: format, Flux, clippy, release packaging, docfit, truefit, then nextest under `slimfit check`.

Flux comes from Homebrew's `sunfmin/tap/flux-toolchain`, with the `fixpoint`, `z3` and Rust nightly it runs on; `./verify.sh` refuses an older or missing one, and `./verify.sh install` installs or upgrades it. The `flux-rs` crates in `Cargo.toml` are pinned to the Flux commit that `brew info sunfmin/tap/flux-toolchain` names.

The effect crate, `crates/cli`, owns native reads, CLI execution and JSON. The policy crate has no I/O and every function passes Flux. Integration tests run the real binary with a cargo example standing in for each Apple CLI on `PATH`, and native fixtures in place of native reads ([ADR-0011](docs/adr/0011-fixtures-replace-only-what-a-test-names.md)). Build the stand-in with `cargo build --example probe-cli` before running one integration test; the gate builds it.

[GLOSSARY.md](GLOSSARY.md) defines the domain language. [docs/adr](docs/adr) records the decisions: the platform, the sources, observing only, the scope, the Windows, and that hostvitals is the host's one observer.

factorium cuts releases on an Apple Silicon Mac with Rosetta and stable Rust's two Mac targets: `packaging/release.sh cut` is the sequence and lists each step. The formula, generated from the archives, goes to `sunfmin/homebrew-tap`; its `desc` is `crates/cli/Cargo.toml`'s `description`, checked by the release.
