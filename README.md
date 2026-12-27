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

Build locally with `cargo build --locked -p hostvitals` on macOS arm64 or x86_64. Install nextest with `brew install cargo-nextest`. The gate checks formatting, Flux, Clippy, release packaging, Docfit and Truefit, then runs nextest under `slimfit check`.

Flux comes from Homebrew's `sunfmin/tap/flux-toolchain`, with the `fixpoint`, `z3` and Rust nightly it runs on; `./verify.sh` refuses an older or missing one, and `./verify.sh install` installs or upgrades it. The `flux-rs` crates in `Cargo.toml` are pinned to the Flux commit that `brew info sunfmin/tap/flux-toolchain` names.

The effect crate, `crates/cli`, owns native reads, CLI execution and JSON. The policy crate has no I/O and every function passes Flux. Integration tests run the real binary with a cargo example standing in for each Apple CLI on `PATH`, and native fixtures in place of native reads ([ADR-0011](docs/adr/0011-fixtures-replace-only-what-a-test-names.md)). Build the stand-in with `cargo build --example probe-cli` before running one integration test; the gate builds it.

[GLOSSARY.md](GLOSSARY.md) defines the domain language. [docs/adr](docs/adr) records the decisions: the platform, the sources, observing only, the scope, the Windows, and that hostvitals is the host's one observer.

## Coordinating changes

One director coordinates work with `ringmaster` in one directory on the default branch, `main`. The director runs `./gate.sh` once on the combined change and pushes `main` directly when it passes. Keep deferred work in GitHub issues.

Review tasks with `slimfit next --all`, `truefit next --all` or `docfit next --all`. From their Rex pane, the director can assign one with `ringmaster start` or queue a batch when the tool's `next --help` lists `--plan`.

```sh
slimfit next --all --plan | ringmaster plan --crew 'hostvitals tests' --plan-file -
```

Keep `ringmaster wait` running to start dependent tasks and receive reports. Review decisions and results with `ringmaster log`.

## Releases

The gate runs `sendoff check` offline on an Apple Silicon Mac with Rosetta and both stable Rust Mac targets.

Wait for the owner to request a release. Run `sendoff plan hostvitals`, review the version, commits and any refusals, then run `sendoff run <plan id>`.

The [tap's `hostvitals-vX.Y.Z` release](https://github.com/sunfmin/homebrew-tap/releases) carries the signed and notarized universal Mac binary. Earlier archives stay on [this repository's releases](https://github.com/sunfmin/hostvitals/releases).
