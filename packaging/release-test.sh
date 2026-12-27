#!/usr/bin/env bash
# Exercises release.sh at its command-line interface, with real Mach-O
# binaries and a local tap. GitHub is the only publishing stand-in.
set -euo pipefail
# Fixtures own their build and distribution directories, regardless of the caller.
unset CARGO_TARGET_DIR DIST
cd "$(dirname "$0")/.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

fail() { echo "release test: $*" >&2; exit 1; }
fixture() {
    repo="$scratch/repo"
    mkdir -p "$repo/packaging"
    cp packaging/release.sh "$repo/packaging/"
    cp Cargo.toml Cargo.lock "$repo/"
    cp -R crates skills "$repo/"
    printf '/target/\n/dist/\n' >"$repo/.gitignore"
    git -C "$repo" init -q
    git -C "$repo" config user.name 'Release Test'
    git -C "$repo" config user.email 'release-test@example.invalid'
    git -C "$repo" add .
    git -C "$repo" commit -qm 'Fixture'
    v=$("$repo/packaging/release.sh" version)
    git -C "$repo" tag "v$v"
}
run() { "$repo/packaging/release.sh" "$@"; }
refuses() {
    if run "$@" >"$scratch/output" 2>&1; then fail "accepted $*"; fi
}
# Where rustup's cargo builds: its target directory, CARGO_TARGET_DIR's when set.
binary() {
    destination=${CARGO_TARGET_DIR:-$repo/target}/$1/release
    architecture=$2
    release=$3
    mkdir -p "$destination"
    printf '#include <stdio.h>\nint main(void) { puts("hostvitals %s"); return 0; }\n' "$release" >"$scratch/main.c"
    clang -arch "$architecture" "$scratch/main.c" -o "$destination/hostvitals"
}
binaries() {
    binary aarch64-apple-darwin arm64 "$v"
    binary x86_64-apple-darwin x86_64 "$v"
}

# GitHub's stand-in: a local tap and release directory behind a fake gh.
github() {
    export RELEASE_TEST_TAP="$scratch/tap.git" RELEASE_TEST_RELEASES="$scratch/releases"
    git init --bare -q "$RELEASE_TEST_TAP"
    git clone -q "$RELEASE_TEST_TAP" "$scratch/tap-seed" 2>/dev/null
    git -C "$scratch/tap-seed" -c user.name=Test -c user.email=test@example.invalid commit --allow-empty -qm 'Tap'
    git -C "$scratch/tap-seed" push -q origin HEAD
    mkdir -p "$scratch/tools" "$RELEASE_TEST_RELEASES"
    cat >"$scratch/tools/gh" <<'SH'
#!/bin/sh
set -eu
if [ "$1 $2" = 'repo clone' ]; then
    [ "${RELEASE_TEST_FAIL_TAP:-}" != yes ] || exit 1
    [ "$3" = sunfmin/homebrew-tap ] || exit 2
    exec git clone --quiet "$RELEASE_TEST_TAP" "$4"
fi
[ "$1" = release ] || exit 2
operation=$2
tag=$3
shift 3
destination=$RELEASE_TEST_RELEASES/$tag
case "$operation" in
view) [ -d "$destination" ]; exit ;;
create) mkdir -p "$destination" ;;
upload) [ -d "$destination" ] || exit 1 ;;
*) exit 2 ;;
esac
while [ "$#" -gt 0 ]; do
    case "$1" in
    -R|--repo) [ "$2" = sunfmin/hostvitals ] || exit 2; shift 2 ;;
    --title) shift 2 ;;
    --verify-tag|--generate-notes|--clobber) shift ;;
    *) cp "$1" "$destination/"; shift ;;
    esac
done
SH
    chmod +x "$scratch/tools/gh"
    export PATH="$scratch/tools:$PATH"
    export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.invalid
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
    # Like huacnlee/cargo, it ignores CARGO_TARGET_DIR, builds into ./target
    # and says so in what it reports.
    cat >"$scratch/tools/cargo" <<'SH'
#!/bin/sh
set -eu
unset CARGO_TARGET_DIR
if [ "$1" != build ]; then exec "$RELEASE_TEST_CARGO" "$@"; fi
[ "$RUSTUP_TOOLCHAIN" = stable ] || exit 1
printf '%s\n' "$*" >>"$RELEASE_TEST_CALLS"
while [ "$1" != --target ]; do shift; done
target=$2
case "$target" in aarch64-apple-darwin) architecture=arm64 ;; x86_64-apple-darwin) architecture=x86_64 ;; *) exit 2 ;; esac
mkdir -p "target/$target/release"
printf '#include <stdio.h>\nint main(void) { puts("hostvitals %s"); return 0; }\n' "$RELEASE_TEST_VERSION" |
    clang -arch "$architecture" -x c - -o "target/$target/release/hostvitals"
SH
    chmod +x "$scratch/tools/"*
    export PATH="$scratch/tools:$PATH"
}

case "${1:-all}" in
all)
    # Exercise every fixture with build and distribution overrides from the caller.
    export CARGO_TARGET_DIR="$scratch/inherited-target" DIST="$scratch/inherited-dist"
    for test in set check build package formula desc when dry-run publish cut; do
        "$root/packaging/release-test.sh" "$test"
    done
    ;;
publish)
    fixture
    binaries
    run package >/dev/null
    github
    export RELEASE_TEST_FAIL_TAP=yes
    refuses publish
    for file in "hostvitals-$v-macos-arm64.tar.gz" "hostvitals-$v-macos-x86_64.tar.gz" SHA256SUMS hostvitals.rb; do
        [ -s "$RELEASE_TEST_RELEASES/v$v/$file" ] || fail "release lacks $file before tap push"
    done
    unset RELEASE_TEST_FAIL_TAP
    run publish
    run formula >"$scratch/expected.rb"
    git --git-dir="$RELEASE_TEST_TAP" show HEAD:Formula/hostvitals.rb >"$scratch/pushed.rb"
    cmp "$scratch/expected.rb" "$scratch/pushed.rb"
    before=$(git --git-dir="$RELEASE_TEST_TAP" rev-parse HEAD)
    run publish
    [ "$(git --git-dir="$RELEASE_TEST_TAP" rev-parse HEAD)" = "$before" ] || fail 'retry made a redundant tap commit'
    cmp "$scratch/expected.rb" "$RELEASE_TEST_RELEASES/v$v/hostvitals.rb"
    (cd "$RELEASE_TEST_RELEASES/v$v" && shasum -a 256 -c SHA256SUMS)
    echo 'release test: publish passed'
    ;;
build)
    fixture
    toolchain
    export CARGO_TARGET_DIR="$scratch/ignored-target"
    export RELEASE_TEST_NO_INTEL=yes
    refuses doctor
    grep -q 'rustup target add --toolchain stable x86_64-apple-darwin' "$scratch/output"
    refuses build
    [ ! -e "$scratch/calls" ] || fail 'built before checking prerequisites'
    unset RELEASE_TEST_NO_INTEL
    run doctor
    run build
    [ "$(wc -l <"$scratch/calls" | tr -d ' ')" = 2 ] || fail 'did not build exactly two targets'
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        grep -q "build --release --locked -p hostvitals --target $target" "$scratch/calls"
    done
    run package >/dev/null
    [ ! -e "$CARGO_TARGET_DIR" ] || fail 'the fixture cargo honoured CARGO_TARGET_DIR'
    echo 'release test: build passed'
    ;;
formula)
    fixture
    refuses formula
    binaries
    run package >/dev/null
    run formula >"$scratch/hostvitals.rb"
    ruby - "$scratch/hostvitals.rb" "$repo/dist" "$v" <<'RUBY'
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
    run formula >"$scratch/no-skill.rb"
    ! grep -q 'audience\|agent-when' "$scratch/no-skill.rb" || fail 'formula marked for agents without a skill'
    ruby -c "$scratch/no-skill.rb" >/dev/null
    echo 'release test: formula passed'
    ;;
package)
    fixture
    binaries
    binary x86_64-apple-darwin x86_64 "$v+1.g1234567"
    refuses package
    [ ! -e "$repo/dist/hostvitals-$v-macos-arm64.tar.gz" ] || fail 'partial package before checking both versions'
    binary x86_64-apple-darwin arm64 "$v"
    refuses package
    binary x86_64-apple-darwin x86_64 "$v"
    run package
    for arch in arm64 x86_64; do
        file="$repo/dist/hostvitals-$v-macos-$arch.tar.gz"
        [ "$(tar -tzf "$file")" = hostvitals ] || fail "archive contents: $file"
        mkdir -p "$scratch/$arch"
        tar -xzf "$file" -C "$scratch/$arch"
        [ "$(lipo -archs "$scratch/$arch/hostvitals")" = "$arch" ] || fail "archive arch: $arch"
        [ "$(arch "-$arch" "$scratch/$arch/hostvitals" --version)" = "hostvitals $v" ] || fail "archive version: $arch"
    done
    (cd "$repo/dist" && shasum -a 256 -c SHA256SUMS)
    DIST="$scratch/archives with spaces" run package >/dev/null
    (cd "$scratch/archives with spaces" && shasum -a 256 -c SHA256SUMS)
    # rustup's cargo builds in CARGO_TARGET_DIR; ./target's binaries are not it.
    export CARGO_TARGET_DIR="$scratch/configured-target"
    refuses package
    grep -q "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/hostvitals is missing" "$scratch/output" || fail "package did not look in CARGO_TARGET_DIR: $(cat "$scratch/output")"
    binaries
    run package >/dev/null
    echo 'release test: package passed'
    ;;
desc)
    fixture
    binaries
    run package >/dev/null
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
        refuses formula
        grep -qF "${case#*|}" "$scratch/output" || fail "'${case%%|*}' refused without naming its rule: $(cat "$scratch/output")"
        refuses desc
        refuses dry-run v9.8.7
    done
    describe "$(printf 'x%.0s' $(seq 80))"
    run desc >/dev/null
    describe "Reads a Mac's CPU, memory, disk and process health without changing anything"
    [ "$(run desc)" = "Reads a Mac's CPU, memory, disk and process health without changing anything" ]
    run formula >/dev/null
    echo 'release test: desc passed'
    ;;
when)
    fixture
    binaries
    run package >/dev/null
    skill="$repo/skills/hostvitals/SKILL.md"
    refuses_description() {
        for command in when build formula 'dry-run v9.8.7'; do
            # shellcheck disable=SC2086 # the command's words
            refuses $command
            grep -qF "skills/hostvitals/SKILL.md's description $1" "$scratch/output" || fail "$command refused without naming the rule: $(cat "$scratch/output")"
        done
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
    # A cut refuses it before it commits, tags or builds anything.
    git -C "$repo" commit -qam 'No when'
    head=$(git -C "$repo" rev-parse HEAD)
    refuses cut v9.8.7
    [ "$(git -C "$repo" rev-parse HEAD)" = "$head" ] || fail 'a cut refused for its when committed first'
    [ -z "$(git -C "$repo" tag -l v9.8.7)" ] || fail 'a cut refused for its when tagged first'
    echo 'release test: when passed'
    ;;
dry-run)
    fixture
    run dry-run v9.8.7 >"$scratch/dry.rb"
    [ ! -e "$repo/dist" ] || fail 'the dry run made archives'
    ruby -c "$scratch/dry.rb" >/dev/null
    grep -q '^  version "9.8.7"$' "$scratch/dry.rb" || fail 'the dry run is not at its version'
    [ "$(grep -c '^    sha256 "@SHA256@"$' "$scratch/dry.rb")" = 2 ] || fail 'the dry run does not leave both sha256 as @SHA256@'
    [ "$(sed -n 2,3p "$scratch/dry.rb")" = "$(printf '  # audience: agent\n  # agent-when: %s' "$(run when)")" ] || fail 'the dry run lacks the agent markers'
    echo 'release test: dry-run passed'
    ;;
cut)
    fixture
    git -C "$repo" tag -d "v$v" >/dev/null
    git init --bare -q "$scratch/origin.git"
    git -C "$repo" remote add origin "$scratch/origin.git"
    git -C "$repo" push -q origin HEAD
    toolchain
    github
    export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.invalid
    export RELEASE_TEST_VERSION=9.8.7
    refuses cut 9.8.7
    grep -qF 'clean checkout' "$scratch/output" || fail "cut did not explain its prerequisites: $(cat "$scratch/output")"
    grep -qF 'packaging/release.sh cut v1.2.3' "$scratch/output" || fail "cut did not show a valid tag: $(cat "$scratch/output")"
    export RELEASE_TEST_FAIL_TAP=yes
    refuses cut v9.8.7
    [ -z "$(git -C "$repo" ls-remote origin refs/tags/v9.8.7)" ] || fail 'a failed cut left its tag on origin'
    [ -z "$(git -C "$repo" tag -l v9.8.7)" ] || fail 'a failed cut left its tag here'
    unset RELEASE_TEST_FAIL_TAP
    git -C "$repo" reset -q --hard HEAD~1
    run cut v9.8.7 >/dev/null
    head=$(git -C "$repo" rev-parse HEAD)
    [ "$(git -C "$repo" log -1 --format=%s)" = 'hostvitals 9.8.7' ] || fail 'the cut did not commit its version'
    [ "$(git -C "$repo" ls-remote origin refs/tags/v9.8.7 | cut -f1)" = "$head" ] || fail "origin's v9.8.7 is not the cut's commit"
    [ -z "$(git -C "$repo" tag -l v9.8.7)" ] || fail 'the cut left a local tag'
    git --git-dir="$RELEASE_TEST_TAP" show HEAD:Formula/hostvitals.rb >"$scratch/pushed.rb"
    grep -q '^  version "9.8.7"$' "$scratch/pushed.rb" || fail 'the tap lacks 9.8.7'
    grep -qx '  # audience: agent' "$scratch/pushed.rb" || fail 'the tap formula lacks its audience marker'
    [ -s "$RELEASE_TEST_RELEASES/v9.8.7/hostvitals-9.8.7-macos-arm64.tar.gz" ] || fail 'the release lacks its archive'
    echo 'release test: cut passed'
    ;;
check)
    fixture
    refuses check v9.9.9
    run check "v$v"
    echo '# changed' >>"$repo/Cargo.toml"
    refuses check "v$v"
    git -C "$repo" add Cargo.toml
    git -C "$repo" commit -qm 'Past the tag'
    refuses check "v$v"
    echo 'release test: check passed'
    ;;
set)
    fixture
    run set 7.8.9
    [ "$(run version)" = 7.8.9 ] || fail 'version was not set'
    for name in hostvitals hostvitals-policy; do
        got=$(awk -v name="$name" '$0 == "name = \"" name "\"" { found=1; next } found && /^version = / { print; exit }' "$repo/Cargo.lock")
        [ "$got" = 'version = "7.8.9"' ] || fail "$name lock version: $got"
    done
    cp "$repo/Cargo.lock" "$scratch/lock"
    run set 7.8.9
    cmp "$scratch/lock" "$repo/Cargo.lock"
    refuses set '1.2.3" bad'
    refuses set $'1.2.3\nbad'
    [ "$(run version)" = 7.8.9 ] || fail 'invalid version changed manifest'
    echo 'release test: set passed'
    ;;
*) fail 'usage: release-test.sh set|check|build|package|formula|desc|when|dry-run|publish|cut' ;;
esac
