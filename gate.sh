#!/usr/bin/env bash
# The director runs this once on the combined change before pushing main.
set -euo pipefail
cd "$(dirname "$0")"

# It runs on rustup's cargo, on the stable toolchain rust-toolchain.toml names,
# the one the release builds on, whatever the shell that started it has on its
# PATH: a Homebrew `cargo` ahead of rustup's breaks when Homebrew moves a
# library under it. Flux's attributes expand to nothing there; ./verify.sh
# checks them, with the tap's Flux on the nightly it runs on.
PATH="$HOME/.cargo/bin:$PATH"
export PATH

cargo fmt --all --check

# The gate's reading of Flux's summaries is itself tested.
./flux-summary-test.sh >/dev/null
# So is its choice of checker.
./verify-test.sh >/dev/null

# Flux runs first, alone: beside the tests it shares the cores, and its time
# measures them. A solver query past twenty seconds fails naming its function
# (`-Ffixpoint-timeout`), it checks on past an error so one run names every
# slow function (`-Fcatch-bugs`), and it reports the slowest (`-Ftimings`).
# Every function of every pure crate is checked: Flux's summary of each one
# must say `0 trusted; 0 ignored` (./flux-summary.sh reads it).
FLUXFLAGS=""
export FLUXFLAGS
flux_log=$(mktemp)
trap 'rm -f "$flux_log"' EXIT
./verify.sh --message-format=json-render-diagnostics >"$flux_log" 2>&1 && flux_status=0 || flux_status=$?
awk '!/^\{/' "$flux_log" >&2
[ "$flux_status" -eq 0 ] || exit "$flux_status"
# shellcheck disable=SC2046
./flux-summary.sh "$flux_log" $(./verify.sh --list)

cargo clippy --workspace --all-targets --quiet -- -D warnings

packaging/release-test.sh

# Each document in its one home, within its budget (docfit.toml).
docfit check

# Every tie to the real system truefit can judge without it (truefit.toml).
truefit_said=$(truefit --version 2>&1) || truefit_said="no truefit: $truefit_said"
truefit_has=$(printf '%s\n' "$truefit_said" | sed -n 's/^truefit \([0-9]*\.[0-9]*\.[0-9]*\).*/\1/p')
if [ "$(printf '%s\n' 0.1.44 "$truefit_has" | sort -t. -k1,1n -k2,2n -k3,3n | sed -n 1p)" != 0.1.44 ]; then
    echo "gate: \`truefit check\` needs truefit 0.1.44 or newer, and this is: $truefit_said. Upgrade it: brew upgrade sunfmin/tap/truefit (or brew install sunfmin/tap/truefit)." >&2
    exit 1
fi
truefit check

# The tests, run by slimfit under nextest, which holds each to the limit
# .config/nextest.toml gives; slimfit.toml builds the stand-in they drive
# first. slimfit holds the suite to its baseline (.slimfit/baseline.json).
slimfit check
