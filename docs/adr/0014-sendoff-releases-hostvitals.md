# Release hostvitals with sendoff

Only when the owner asks for a release, run `sendoff plan hostvitals`. Review the commits, version, dependency order and any refusals, then run `sendoff run <plan id>`.

The gate uses Docfit, Truefit and Slimfit. When they ship together, sendoff installs their new versions before it gates hostvitals. It updates the workspace version in `Cargo.toml` and `Cargo.lock`, runs the gate and manages the tag. The gate runs `sendoff check` before the tag exists, so packaging uses the Cargo version without the checkout suffix.

The [tap's release workflow](https://github.com/sunfmin/homebrew-tap/blob/main/.github/workflows/release.yml) keeps the signing credentials in one place. It checks out the tag and runs `packaging/release.sh build vX.Y.Z OUT` to build a universal macOS executable (ADR-0001) and a formula template. On the runner, Cargo can fetch the locked dependencies.

The tap signs the executable with Developer ID, notarizes it, publishes the archive on its `hostvitals-vX.Y.Z` release and fills in the formula's URL and SHA-256. Earlier archives stay on this repository's releases.
