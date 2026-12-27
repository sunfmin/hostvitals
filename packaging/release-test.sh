#!/usr/bin/env bash
# Exercise both sendoff entry points with Mach-O fixtures and local stand-ins.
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
    v=$(cargo pkgid --offline --locked -p hostvitals | sed 's/.*[#@]//')
    toolchain
}
run() { "$repo/packaging/release.sh" "$@"; }
refuses() {
    if run "$@" >"$scratch/output" 2>&1; then fail "accepted $*"; fi
}
# The GitHub release and the tap both stay in the fixture.
github() {
    export RELEASE_TEST_TAP="$scratch/hostvitals.rb" RELEASE_TEST_RELEASES="$scratch/releases"
    mkdir -p "$scratch/tools" "$RELEASE_TEST_RELEASES"
    cat >"$scratch/tools/gh" <<'SH'
#!/bin/sh
set -eu
if [ "$1 $2" = 'repo clone' ]; then
    [ "$3" = sunfmin/homebrew-tap ] || exit 2
    mkdir -p "$4/Formula"
    exit 0
fi
[ "$1 $2" = "release create" ] || exit 2
destination=$RELEASE_TEST_RELEASES/$3
mkdir "$destination"
shift 3
while [ "$#" -gt 0 ]; do
    case "$1" in
    -R|--repo) [ "$2" = sunfmin/hostvitals ] || exit 2; shift 2 ;;
    --title) shift 2 ;;
    --verify-tag) shift ;;
    --notes-file) cp "$2" "$destination/notes"; shift 2 ;;
    *) cp "$1" "$destination/"; shift ;;
    esac
done
SH
    cat >"$scratch/tools/git" <<'SH'
#!/bin/sh
set -eu
[ "$1" = -C ] || exit 2
case "$3" in
add|commit) ;;
push) cp "$2/Formula/hostvitals.rb" "$RELEASE_TEST_TAP" ;;
*) exit 2 ;;
esac
SH
    chmod +x "$scratch/tools/gh" "$scratch/tools/git"
    [ "$(command -v gh)" = "$scratch/tools/gh" ] && [ "$(command -v git)" = "$scratch/tools/git" ] || fail 'missing publishing stand-ins'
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
target) printf 'aarch64-apple-darwin\n'; [ "${RELEASE_TEST_NO_INTEL:-}" = yes ] || echo x86_64-apple-darwin ;;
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
    for test in build package publish desc when dry-run; do
        "$root/packaging/release-test.sh" "$test"
    done
    ;;
build)
    fixture
    export CARGO_TARGET_DIR="$scratch/ignored-target" RELEASE_TEST_IGNORE_TARGET=yes
    export RELEASE_TEST_NO_INTEL=yes
    refuses doctor
    grep -q 'rustup target add --toolchain stable x86_64-apple-darwin' "$scratch/output"
    refuses build "v$v" "$out"
    [ ! -e "$scratch/calls" ] || fail 'built before checking prerequisites'
    unset RELEASE_TEST_NO_INTEL
    run doctor
    refuses build v9.8.7 "$out"
    [ ! -e "$scratch/calls" ] || fail 'built with a version different from Cargo'
    run build "v$v" "$out"
    [ "$(wc -l <"$scratch/calls" | tr -d ' ')" = 2 ] || fail 'did not build exactly two targets'
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        grep -q "build --release --locked --offline -p hostvitals --target $target" "$scratch/calls"
    done
    [ "$(lipo -archs "$out/hostvitals")" = "x86_64 arm64" ] || fail 'expected a universal executable'
    [ "$("$out/hostvitals" --version)" = "hostvitals $v" ] || fail 'wrong sendoff version'
    run dry-run "v$v" >"$scratch/template.rb"
    cmp "$scratch/template.rb" "$out/hostvitals.rb"
    [ ! -e "$CARGO_TARGET_DIR" ] || fail 'the fixture cargo honoured CARGO_TARGET_DIR'
    echo 'release test: build passed'
    ;;
publish)
    fixture
    run build "v$v" "$out"
    mv "$repo/target" "$scratch/unused"
    github
    printf 'Release notes\nAnother change\n' >"$scratch/notes"
    refuses publish v9.8.7 "$out" "$scratch/notes"
    [ ! -e "$RELEASE_TEST_TAP" ] || fail 'pushed a different version'
    run publish "v$v" "$out" "$scratch/notes"
    release="$RELEASE_TEST_RELEASES/v$v"
    cmp "$release/notes" "$scratch/notes"
    cmp "$release/hostvitals.rb" "$RELEASE_TEST_TAP"
    (cd "$release" && shasum -a 256 -c SHA256SUMS)
    for arch in arm64 x86_64; do
        file="$release/hostvitals-$v-macos-$arch.tar.gz"
        [ "$(tar -tzf "$file")" = hostvitals ] || fail "archive contents: $file"
        mkdir -p "$scratch/$arch"
        tar -xzf "$file" -C "$scratch/$arch"
        case "$arch" in arm64) target=aarch64-apple-darwin ;; x86_64) target=x86_64-apple-darwin ;; esac
        cmp "$scratch/unused/$target/release/hostvitals" "$scratch/$arch/hostvitals"
        [ "$(lipo -archs "$scratch/$arch/hostvitals")" = "$arch" ] || fail "archive arch: $arch"
        [ "$(arch "-$arch" "$scratch/$arch/hostvitals" --version)" = "hostvitals $v" ] || fail "archive version: $arch"
    done
    refuses publish "v$v" "$out" "$scratch/notes"
    ruby - "$RELEASE_TEST_TAP" "$release" "$v" <<'RUBY'
require 'digest'
class Formula
  class << self
    attr_reader :urls, :hashes, :release_test
    def method_missing(*)
      nil
    end
    def on_arm(&block)
      block.call
    end
    alias on_intel on_arm
    def url(value)
      (@urls ||= []) << value
    end
    def sha256(value)
      (@hashes ||= []) << value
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
version = ARGV[2]
ENV['EXPECTED_VERSION'] = version
%w[arm64 x86_64].each_with_index do |arch, index|
  archive = "hostvitals-#{version}-macos-#{arch}.tar.gz"
  expected = "https://github.com/sunfmin/hostvitals/releases/download/v#{version}/#{archive}"
  raise Hostvitals.urls.inspect unless Hostvitals.urls[index] == expected
  raise 'wrong hash' unless Hostvitals.hashes[index] == Digest::SHA256.file("#{ARGV[1]}/#{archive}").hexdigest
end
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
    echo 'release test: publish passed'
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
    [ "$(grep -c '^    url "@URL@"$' "$scratch/dry.rb")" = 2 ] || fail 'missing URL placeholders'
    [ "$(grep -c '^    sha256 "@SHA256@"$' "$scratch/dry.rb")" = 2 ] || fail 'missing SHA-256 placeholders'
    [ "$(sed -n 2,3p "$scratch/dry.rb")" = "$(printf '  # audience: agent\n  # agent-when: %s' "$(run when)")" ] || fail 'the dry run lacks the agent markers'
    echo 'release test: dry-run passed'
    ;;
*) fail 'usage: release-test.sh build|package|publish|desc|when|dry-run' ;;
esac
