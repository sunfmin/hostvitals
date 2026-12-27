#!/usr/bin/env bash
# Check the tap's build and formula with a stand-in toolchain and real Mach-O slices.
set -euo pipefail
unset CARGO_TARGET_DIR
cd "$(dirname "$0")/.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

fail() { echo "release test: $*" >&2; exit 1; }
fixture() {
    repo="$scratch/hostvitals"
    out="$scratch/out with spaces"
    mkdir -p "$repo/packaging"
    cp packaging/release.sh "$repo/packaging/"
    cp Cargo.toml Cargo.lock "$repo/"
    cp -R crates skills "$repo/"
    v=$(cargo pkgid --locked -p hostvitals | sed 's/.*[#@]//')
    toolchain
}
run() { "$repo/packaging/release.sh" "$@"; }
refuses() {
    if run "$@" >"$scratch/output" 2>&1; then fail "accepted $*"; fi
}
# rustup's stand-in, and a cargo that builds a binary printing the version.
toolchain() {
    mkdir -p "$scratch/tools"
    export RELEASE_TEST_CARGO
    RELEASE_TEST_CARGO=$(rustup which --toolchain stable cargo)
    export RELEASE_TEST_TOOLS="$scratch/tools" RELEASE_TEST_CALLS="$scratch/calls" RELEASE_TEST_VERSION="$v"
    cat >"$scratch/tools/rustup" <<'SH'
#!/bin/sh
case "$1" in
which) echo "$RELEASE_TEST_TOOLS/cargo" ;;
target)
    if [ "$2" = add ]; then
        echo "$*" >>"$RELEASE_TEST_TOOLS/added"
        exit
    fi
    echo aarch64-apple-darwin
    if [ "${RELEASE_TEST_NO_INTEL:-}" != yes ] || [ -e "$RELEASE_TEST_TOOLS/added" ]; then echo x86_64-apple-darwin; fi
    ;;
*) exit 2 ;;
esac
SH
    # Exercise both a configured target directory and a cargo that ignores it.
    cat >"$scratch/tools/cargo" <<'SH'
#!/bin/sh
set -eu
[ "${RELEASE_TEST_IGNORE_TARGET:-}" != yes ] || unset CARGO_TARGET_DIR
if [ "$1" != build ]; then exec "$RELEASE_TEST_CARGO" "$@"; fi
[ "$RUSTUP_TOOLCHAIN" = stable ] && [ "$HOSTVITALS_RELEASE" = 1 ] || exit 1
printf '%s\n' "$*" >>"$RELEASE_TEST_CALLS"
while [ "$1" != --target ]; do shift; done
target=$2
case "$target" in
aarch64-apple-darwin) architecture=arm64 ;;
x86_64-apple-darwin) architecture=${RELEASE_TEST_INTEL_ARCH:-x86_64}
    RELEASE_TEST_VERSION=${RELEASE_TEST_INTEL_VERSION:-$RELEASE_TEST_VERSION} ;;
*) exit 2 ;;
esac
dst=${CARGO_TARGET_DIR:-target}/$target/release
mkdir -p "$dst"
printf '#include <stdio.h>\nint main(void) { puts("hostvitals %s"); return 0; }\n' "$RELEASE_TEST_VERSION" |
    clang -arch "$architecture" -x c - -o "$dst/hostvitals"
SH
    chmod +x "$scratch/tools/"*
    export PATH="$scratch/tools:$PATH"
}

case "${1:-all}" in
all)
    export CARGO_TARGET_DIR="$scratch/inherited-target"
    for test in build package formula desc when dry-run; do
        "$root/packaging/release-test.sh" "$test"
    done
    ;;
build)
    fixture
    export CARGO_TARGET_DIR="$scratch/ignored-target" RELEASE_TEST_IGNORE_TARGET=yes
    export RELEASE_TEST_NO_INTEL=yes
    refuses doctor
    grep -q 'rustup target add --toolchain stable x86_64-apple-darwin' "$scratch/output"
    CARGO_NET_OFFLINE=true refuses build "v$v" "$out"
    [ ! -e "$scratch/tools/added" ] || fail 'installed a target in the offline check'
    [ ! -e "$scratch/calls" ] || fail 'built before checking prerequisites'
    refuses build v9.8.7 "$out"
    [ ! -e "$scratch/calls" ] || fail 'built with a version different from Cargo'
    CARGO_NET_OFFLINE=false run build "v$v" "$out"
    grep -q 'x86_64-apple-darwin' "$scratch/tools/added" || fail 'missing Intel target on the tap runner'
    run doctor
    [ "$(wc -l <"$scratch/calls" | tr -d ' ')" = 2 ] || fail 'did not build exactly two targets'
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        grep -qx "build --release --locked -p hostvitals --target $target" "$scratch/calls"
    done
    [ "$(lipo -archs "$out/hostvitals")" = "x86_64 arm64" ] || fail 'expected a universal executable'
    [ "$("$out/hostvitals" --version)" = "hostvitals $v" ] || fail 'wrong sendoff version'
    run dry-run "v$v" >"$scratch/template.rb"
    cmp "$scratch/template.rb" "$out/hostvitals.rb"
    [ ! -e "$CARGO_TARGET_DIR" ] || fail 'the fixture cargo honoured CARGO_TARGET_DIR'
    echo 'release test: build passed'
    ;;
formula)
    fixture
    run dry-run "v$v" >"$scratch/hostvitals.rb"
    ruby - "$scratch/hostvitals.rb" "$v" <<'RUBY'
class Formula
  class << self
    attr_reader :release_test
    def method_missing(*)
      nil
    end
    def test(&block)
      @release_test = block
    end
  end
  def version
    ENV.fetch('EXPECTED_VERSION')
  end
  def bin
    '/installed/bin'
  end
  def shell_output(command)
    raise command unless command == '/installed/bin/hostvitals --version'
    "hostvitals #{version}\n"
  end
  def assert_equal(expected, actual)
    raise "#{expected} != #{actual}" unless expected == actual
  end
end
load ARGV[0]
ENV['EXPECTED_VERSION'] = ARGV[1]
formula = Hostvitals.new
raise 'root caveat' unless formula.caveats.include?('root') && formula.caveats.include?('skipped')
formula.instance_eval(&Hostvitals.release_test)
RUBY
    [ "$(grep -c '^  # audience: agent$' "$scratch/hostvitals.rb")" = 1 ] || fail 'formula lacks one audience marker beside the skill'
    [ "$(sed -n 2p "$scratch/hostvitals.rb")" = '  # audience: agent' ] || fail 'the audience marker is not the first line in the class'
    [ "$(sed -n 3p "$scratch/hostvitals.rb")" = "  # agent-when: $(run when)" ] || fail "the agent-when line is not the skill's description, after the audience marker"
    grep -qF "desc \"$(run desc)\"" "$scratch/hostvitals.rb" || fail "formula desc is not Cargo.toml's description"
    rm -r "$repo/skills"
    run dry-run "v$v" >"$scratch/no-skill.rb"
    ! grep -q 'audience\|agent-when' "$scratch/no-skill.rb" || fail 'formula marked for agents without a skill'
    ruby -c "$scratch/no-skill.rb" >/dev/null
    echo 'release test: formula passed'
    ;;
package)
    fixture
    export CARGO_TARGET_DIR="$scratch/configured-target"
    RELEASE_TEST_INTEL_VERSION="$v+1.g1234567" refuses build "v$v" "$out"
    grep -qF "$v+1.g1234567" "$scratch/output" || fail 'wrong Intel version went unnoticed'
    RELEASE_TEST_INTEL_ARCH=arm64 refuses build "v$v" "$out"
    grep -qF 'not a thin x86_64 binary' "$scratch/output" || fail 'wrong Intel architecture went unnoticed'
    [ ! -e "$out/hostvitals" ] || fail 'assembled before checking both binaries'
    run build "v$v" "$out"
    [ -x "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/hostvitals" ] || fail 'ignored configured target'
    echo 'release test: package passed'
    ;;
desc)
    fixture
    manifest="$repo/crates/cli/Cargo.toml"
    cp "$manifest" "$scratch/manifest"
    describe() {
        cp "$scratch/manifest" "$manifest"
        if [ "$#" -gt 0 ]; then
            sed -i.bak "s/^description = .*/description = \"$1\"/" "$manifest"
        else
            sed -i.bak '/^description = /d' "$manifest"
        fi
        rm "$manifest.bak"
    }
    # Each bad form is refused by the dry run, naming the rule it breaks.
    for case in \
        '|empty' \
        "$(printf 'x%.0s' $(seq 81))|over 80 characters" \
        "Hostvitals reads a Mac|starts with the tool's name" \
        "The x binary: parses a command|'binary' or 'parses a command'" \
        'Reads things by how it parses a command|parses a command' \
        'Reads a Mac.|ends with a period'; do
        describe "${case%%|*}"
        [ -n "${case%%|*}" ] || describe
        refuses build "v$v" "$out"
        grep -qF "${case#*|}" "$scratch/output" || fail "'${case%%|*}' refused without naming its rule: $(cat "$scratch/output")"
        refuses desc
        refuses dry-run v9.8.7
    done
    describe "$(printf 'x%.0s' $(seq 80))"
    run desc >/dev/null
    describe "Reads a Mac's CPU, memory, disk and process health without changing anything"
    [ "$(run desc)" = "Reads a Mac's CPU, memory, disk and process health without changing anything" ]
    run dry-run "v$v" >/dev/null
    echo 'release test: desc passed'
    ;;
when)
    fixture
    skill="$repo/skills/hostvitals/SKILL.md"
    refuses_description() {
        refuses when
        refuses dry-run "v$v"
        refuses build "v$v" "$out"
        grep -qF "skills/hostvitals/SKILL.md's description $1" "$scratch/output" || fail "wrong rule: $(cat "$scratch/output")"
    }
    # The limit counts characters, including the prefix, even with multibyte text.
    limit="Use when $(printf 'x%.0s' {1..140})é"
    sed -i.bak "s/^description: .*/description: $limit/" "$skill"
    [ "$(run when)" = "$limit" ] || fail 'when changed a 150-character description'
    sed -i.bak '/^description: /s/$/x/' "$skill"
    refuses_description 'is over 150 characters'
    sed -i.bak 's/^description: .*/description: Observes things; use when a Mac is slow./' "$skill"
    rm "$skill.bak"
    refuses_description "does not begin 'Use when'"
    [ ! -e "$scratch/calls" ] || fail 'built before checking the skill'
    echo 'release test: when passed'
    ;;
dry-run)
    fixture
    run dry-run v9.8.7 >"$scratch/dry.rb"
    [ ! -e "$repo/dist" ] || fail 'the dry run made archives'
    ruby -c "$scratch/dry.rb" >/dev/null
    grep -q '^  version "9.8.7"$' "$scratch/dry.rb" || fail 'the dry run is not at its version'
    [ "$(grep -c '^  url "@URL@"$' "$scratch/dry.rb")" = 1 ] || fail 'expected one universal URL'
    [ "$(grep -c '^  sha256 "@SHA256@"$' "$scratch/dry.rb")" = 1 ] || fail 'expected one universal SHA-256'
    ! grep -Eq 'on_arm|on_intel|depends_on arch' "$scratch/dry.rb" || fail 'formula restricts the architecture'
    grep -qx '  depends_on :macos' "$scratch/dry.rb" || fail 'missing macOS dependency'
    [ "$(sed -n 2,3p "$scratch/dry.rb")" = "$(printf '  # audience: agent\n  # agent-when: %s' "$(run when)")" ] || fail 'the dry run lacks the agent markers'
    echo 'release test: dry-run passed'
    ;;
*) fail 'usage: release-test.sh build|package|formula|desc|when|dry-run' ;;
esac
