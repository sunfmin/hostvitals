# Release hostvitals with sendoff

Only when the owner asks for a release, run `sendoff plan hostvitals`. Review the commits, version, dependency order and any refusals, then run `sendoff run <plan id>`.

The gate uses Docfit, Truefit and Slimfit. When they ship together, sendoff installs their new versions before it gates hostvitals. It updates the workspace version in `Cargo.toml` and `Cargo.lock`, runs the gate and manages the tag. The gate runs `sendoff check` before the tag exists, so packaging uses the Cargo version without the checkout suffix.

The tap's workflow would move the downloads to the tap. With `publish = "self"`, `packaging/release.sh` builds a universal executable and a formula template offline, then publishes the two original Mac binaries (ADR-0001) as separate archives on the hostvitals release. It uploads the checksums and formula with the archives, uses sendoff's notes and pushes the formula to the tap.

**Signing blocks a release with sendoff 0.1.0.** It checks for a Developer ID signature on both downloads after publication. The linker signs arm64 ad hoc and leaves x86_64 unsigned. The offline check cannot detect this mismatch.
