#!/bin/sh
# Release operations. The fleet's sequence lives in docs/agents/afkconvoy.md.
#
#   version          print the version Cargo builds
#   set <version>    set the workspace and lockfile versions (X.Y.Z)
#   doctor           check this Mac's stable Rust targets and ability to run both
#                    Mac architectures; report missing prerequisites with fixes
#   check <tag>      require v<version> at HEAD, with a clean checkout
#   build            check the desc and the skill's when, then build both
#                    macOS binaries on stable, at the clean tag
#   package          check both binaries' arch and --version, then archive them
#   desc             check the formula's desc, Cargo.toml's description of
#                    the hostvitals crate, its one home, and print it
#   when             print the description from skills/hostvitals/SKILL.md
#                    if it starts with `Use when` and is at most 150 characters
#   formula          generate a Homebrew formula from the archives on stdout,
#                    publishing nothing. It refuses a desc that breaks a rule
#                    of `desc`'s, and exactly when skills/hostvitals/SKILL.md
#                    exists marks the formula `# audience: agent` and copies
#                    the skill's description as `# agent-when:`, refusing one
#                    that breaks either rule of `when`
#   dry-run <vX.Y.Z> the formula at that version, from no archives, their
#                    sha256 left as @SHA256@: what to run after changing the
#                    desc or the skill's description
#   release          upload archives, checksums and generated formula to GitHub
#   tap              generate and push Formula/hostvitals.rb to sunfmin/tap
#   publish          release, then tap; safe to retry after a partial failure
#   cut <vX.Y.Z>     what factorium.toml's [cut] runs, at the base's tip:
#                    set the version and commit it, tag it, doctor, build,
#                    package, push the tag to origin, publish. factorium then
#                    tags what it left at HEAD (the tag already there) and
#                    upgrades sunfmin/tap/hostvitals. A cut that fails takes
#                    back the tag it pushed, so the next cut is this version
#                    again
#
# DIST overrides dist/. Binaries are read from the target directory cargo
# metadata reports, whatever sets it: huacnlee/cargo ignores CARGO_TARGET_DIR.
# Nothing is installed.
set -eu
cd "$(dirname "$0")/.."
ROOT=$PWD
SCRIPT=$ROOT/packaging/release.sh

NAME=hostvitals
REPO=sunfmin/hostvitals
TAP=sunfmin/homebrew-tap
ARCHES="arm64 x86_64"
DIST=${DIST:-dist}

# Pin both cargo and the rustc it launches to rustup's stable toolchain.
stable() {
    rustup=$(PATH="$PATH:$HOME/.cargo/bin" command -v rustup) || rustup=
    cargo=$([ -n "$rustup" ] && "$rustup" which --toolchain stable cargo 2>/dev/null) || cargo=
    if [ -z "$cargo" ]; then
        echo "release: rustup's stable toolchain is required: rustup toolchain install stable --profile minimal" >&2
        exit 1
    fi
    PATH="$(dirname "$cargo"):$PATH"
    RUSTUP_TOOLCHAIN=stable
    export PATH RUSTUP_TOOLCHAIN
}

version() {
    package_id=$(cargo pkgid --manifest-path "$ROOT/Cargo.toml" --offline --locked -p "$NAME") || return 1
    printf '%s\n' "$package_id" | sed 's/.*[#@]//'
}

check_tag() {
    want="v$(version)"
    at=$(git describe --tags --exact-match --match "$want" 2>/dev/null) || at=
    if [ "$1" != "$want" ] || [ "$at" != "$want" ] || [ -n "$(git status --porcelain)" ]; then
        echo "release: requires a clean checkout of $want, with tag $want: commit changes and check out that tag" >&2
        exit 1
    fi
}

target() {
    case "$1" in
    arm64) echo aarch64-apple-darwin ;;
    x86_64) echo x86_64-apple-darwin ;;
    esac
}

# What cargo metadata reports of this workspace, read by jq's filter $1.
metadata() {
    command -v jq >/dev/null || {
        echo "release: jq reads cargo metadata and is missing: brew install jq" >&2
        exit 1
    }
    cargo metadata --manifest-path "$ROOT/Cargo.toml" --format-version 1 --no-deps --offline --locked 2>/dev/null | jq -er "$1"
}

# Where cargo builds a target's release binary, as cargo itself reports it.
built() {
    target_directory=$(metadata .target_directory) || {
        echo "release: cargo metadata reports no target directory: cargo metadata --format-version 1 --no-deps" >&2
        exit 1
    }
    echo "$target_directory/$(target "$1")/release/$NAME"
}

# The formula's desc: the crate's description, refused, naming the rule, when
# it breaks one. Homebrew caps a desc at 80 characters; the rest keep it a
# plain English sentence of what the tool does.
desc() {
    said=$(metadata ".packages[] | select(.name == \"$NAME\") | .description // \"\"") || said=
    fix="set description in crates/cli/Cargo.toml"
    lower=$(printf '%s' "$said" | tr '[:upper:]' '[:lower:]')
    if [ -z "$said" ]; then
        echo "release: the desc is empty: $fix" >&2
        exit 1
    fi
    if [ "$(printf '%s' "$said" | wc -m | tr -d ' ')" -gt 80 ]; then
        echo "release: the desc is over 80 characters: $fix" >&2
        exit 1
    fi
    case "$lower" in
    "$NAME"*)
        echo "release: the desc starts with the tool's name, $NAME: $fix" >&2
        exit 1
        ;;
    *binary* | *"parses a command"*)
        echo "release: the desc says 'binary' or 'parses a command', words of how it is made, not of what it does: $fix" >&2
        exit 1
        ;;
    *.)
        echo "release: the desc ends with a period: $fix" >&2
        exit 1
        ;;
    esac
    printf '%s\n' "$said"
}

SKILL=skills/$NAME/SKILL.md

# The skill's description goes in the agent's tool list.
when() {
    said=$(awk 'NR == 1 && $0 != "---" { exit } NR > 1 && $0 == "---" { exit } NR > 1 && sub(/^description: */, "") { print; exit }' "$ROOT/$SKILL")
    case "$said" in
    "Use when "*) ;;
    *)
        echo "release: $SKILL's description does not begin 'Use when', when an agent should reach for the tool: write it so" >&2
        exit 1
        ;;
    esac
    if [ "$(printf '%s' "$said" | LC_ALL=en_US.UTF-8 wc -m)" -gt 150 ]; then
        echo "release: $SKILL's description is over 150 characters. Shorten it and move details to the body." >&2
        exit 1
    fi
    printf '%s\n' "$said"
}

# The formula's markers, the first lines inside its class, when the repo
# holds an agent skill; nothing otherwise.
audience() {
    if [ -f "$ROOT/$SKILL" ]; then
        said=$(when)
        printf '\n  # audience: agent\n  # agent-when: %s' "$said"
    fi
}

# The formula at version $1, each archive's sha256 read by $2 <arch>.
formula() {
    desc=$(desc)
    marks=$(audience)
    base=https://github.com/$REPO/releases/download/v$1
    cat <<FORMULA
class Hostvitals < Formula$marks
  desc "$desc"
  homepage "https://github.com/$REPO"
  version "$1"
  license "MIT"

  depends_on :macos

  on_arm do
    url "$base/$NAME-$1-macos-arm64.tar.gz"
    sha256 "$($2 arm64)"
  end
  on_intel do
    url "$base/$NAME-$1-macos-x86_64.tar.gz"
    sha256 "$($2 x86_64)"
  end

  def install
    bin.install "hostvitals"
  end

  def caveats
    <<~EOS
      Some measurements need root and are skipped without it.
      hostvitals never runs sudo itself; skipped measurements name the command
      you can choose to run. Start with \`hostvitals --help\`, then
      \`hostvitals doctor\` to check this Mac's observation capabilities.
    EOS
  end

  test do
    assert_equal "hostvitals #{version}", shell_output("#{bin}/hostvitals --version").strip
  end
end
FORMULA
}

archived_sha() { shasum -a 256 "$DIST/$(archive "$1")" | cut -d' ' -f1; }
placeholder_sha() { echo @SHA256@; }

archive() {
    echo "$NAME-$(version)-macos-$1.tar.gz"
}

# Both must pass before either archive is created. No version check is skipped.
check_binary() {
    built=$(built "$1")
    if [ ! -f "$built" ]; then
        echo "release: $built is missing: packaging/release.sh build" >&2
        exit 1
    fi
    if [ "$(lipo -archs "$built")" != "$1" ]; then
        echo "release: $built is not a thin $1 binary: packaging/release.sh build" >&2
        exit 1
    fi
    said=$(arch "-$1" "$built" --version) || {
        echo "release: cannot check $built --version: packaging/release.sh doctor" >&2
        exit 1
    }
    if [ "$said" != "$NAME $(version)" ]; then
        echo "release: $built --version says '$said', expected '$NAME $(version)': packaging/release.sh build at the clean release tag" >&2
        exit 1
    fi
}

need_archives() {
    for architecture in $ARCHES; do
        if [ ! -f "$DIST/$(archive "$architecture")" ]; then
            echo "release: $DIST/$(archive "$architecture") is missing: packaging/release.sh package" >&2
            exit 1
        fi
    done
}

# Every release binary must be runnable here, including Intel under Rosetta.
doctor() {
    if [ "$(uname -s)" != Darwin ]; then
        echo "release: build on an Apple Silicon Mac with Rosetta; this host is $(uname -s)" >&2
        exit 1
    fi
    stable
    installed=$("$rustup" target list --installed --toolchain stable)
    lacks=
    for architecture in $ARCHES; do
        rust_target=$(target "$architecture")
        if ! printf '%s\n' "$installed" | grep -qx "$rust_target"; then
            echo "release: stable lacks $rust_target: rustup target add --toolchain stable $rust_target" >&2
            lacks=yes
        fi
        if ! arch "-$architecture" /usr/bin/true 2>/dev/null; then
            case "$architecture" in
            x86_64) echo 'release: Intel execution requires Rosetta: softwareupdate --install-rosetta --agree-to-license' >&2 ;;
            arm64) echo 'release: arm64 execution requires an Apple Silicon Mac: run the release there' >&2 ;;
            esac
            lacks=yes
        fi
    done
    [ -z "$lacks" ] || exit 1
}

case "${1:-}" in
version)
    stable
    version
    ;;
set)
    to=${2:?usage: release.sh set <version>}
    case "$to" in
    ''|*[!0-9.]*)
        echo "release: version must be X.Y.Z: packaging/release.sh set 1.2.3" >&2
        exit 2
        ;;
    esac
    if ! printf '%s\n' "$to" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'; then
        echo "release: '$to' is not X.Y.Z: packaging/release.sh set 1.2.3" >&2
        exit 2
    fi
    stable
    sed -i.bak "/^\[workspace\.package\]/,/^\[/ s/^version = \".*\"\$/version = \"$to\"/" Cargo.toml
    rm Cargo.toml.bak
    cargo update --offline --workspace
    [ "$(version)" = "$to" ] || {
        echo "release: Cargo.toml does not build $to: check [workspace.package].version" >&2
        exit 1
    }
    ;;
check)
    stable
    check_tag "${2:?usage: release.sh check <tag>}"
    ;;
doctor)
    doctor
    echo 'release: this Mac builds and runs both macOS architectures'
    ;;
build)
    stable
    desc >/dev/null
    [ ! -f "$ROOT/$SKILL" ] || when >/dev/null
    doctor
    check_tag "v$(version)"
    for architecture in $ARCHES; do
        cargo build --release --locked -p "$NAME" --target "$(target "$architecture")"
    done
    ;;
package)
    stable
    check_tag "v$(version)"
    for architecture in $ARCHES; do check_binary "$architecture"; done
    mkdir -p "$DIST"
    for architecture in $ARCHES; do
        built=$(built "$architecture")
        COPYFILE_DISABLE=1 tar -czf "$DIST/$(archive "$architecture")" --no-xattrs -C "$(dirname "$built")" "$NAME"
        echo "$DIST/$(archive "$architecture")"
    done
    (cd "$DIST" && for architecture in $ARCHES; do shasum -a 256 "$(archive "$architecture")"; done) >"$DIST/SHA256SUMS"
    ;;
desc)
    stable
    desc
    ;;
when)
    when
    ;;
formula)
    stable
    desc >/dev/null
    [ ! -f "$ROOT/$SKILL" ] || when >/dev/null
    need_archives
    formula "$(version)" archived_sha
    ;;
dry-run)
    tag=${2:?usage: release.sh dry-run <vX.Y.Z>}
    stable
    desc >/dev/null
    [ ! -f "$ROOT/$SKILL" ] || when >/dev/null
    formula "${tag#v}" placeholder_sha
    ;;
release)
    stable
    check_tag "v$(version)"
    need_archives
    formula=$DIST/$NAME.rb
    "$SCRIPT" formula >"$formula"
    ruby -c "$formula" >/dev/null
    (cd "$DIST" && for architecture in $ARCHES; do shasum -a 256 "$(archive "$architecture")"; done) >"$DIST/SHA256SUMS"
    set -- "$DIST/SHA256SUMS" "$formula"
    for architecture in $ARCHES; do set -- "$@" "$DIST/$(archive "$architecture")"; done
    if gh release view "v$(version)" -R "$REPO" >/dev/null 2>&1; then
        gh release upload "v$(version)" -R "$REPO" --clobber "$@"
    else
        gh release create "v$(version)" -R "$REPO" --verify-tag --title "$NAME $(version)" --generate-notes "$@"
    fi
    ;;
tap)
    stable
    check_tag "v$(version)"
    need_archives
    formula=$DIST/$NAME.rb
    "$SCRIPT" formula >"$formula"
    ruby -c "$formula" >/dev/null
    tap=$(mktemp -d)
    trap 'rm -rf "$tap"' EXIT
    gh repo clone "$TAP" "$tap" -- --quiet --depth 1
    mkdir -p "$tap/Formula"
    cp "$formula" "$tap/Formula/$NAME.rb"
    git -C "$tap" add "Formula/$NAME.rb"
    if git -C "$tap" diff --cached --quiet; then
        echo "release: the tap already has $NAME $(version)"
    else
        git -C "$tap" commit --quiet -m "$NAME $(version)"
        git -C "$tap" push --quiet origin HEAD
    fi
    ;;
publish)
    "$SCRIPT" release
    "$SCRIPT" tap
    ;;
cut)
    tag=${2:?usage: release.sh cut <vX.Y.Z>}
    to=${tag#v}
    if [ "$tag" = "$to" ] || [ -n "$(git status --porcelain)" ]; then
        echo "release: cut takes vX.Y.Z on a clean checkout, as factorium gives it: packaging/release.sh cut v1.2.3" >&2
        exit 2
    fi
    "$SCRIPT" dry-run "$tag" >/dev/null
    "$SCRIPT" set "$to"
    git commit --quiet -m "$NAME $to" Cargo.toml Cargo.lock
    git tag "$tag"
    pushed=
    # shellcheck disable=SC2329 # run by the trap
    untag() {
        status=$?
        git tag -d "$tag" >/dev/null
        if [ "$status" -ne 0 ] && [ -n "$pushed" ]; then
            git push --quiet origin ":refs/tags/$tag" || echo "release: could not take $tag back from origin: git push origin :refs/tags/$tag" >&2
        fi
        exit "$status"
    }
    trap untag EXIT
    "$SCRIPT" build
    "$SCRIPT" package >/dev/null
    there=$(git ls-remote origin "refs/tags/$tag" | cut -f1)
    if [ -z "$there" ]; then
        git push --quiet origin "refs/tags/$tag"
        pushed=yes
    elif [ "$there" != "$(git rev-parse HEAD)" ]; then
        echo "release: origin's $tag is on $there, not this cut's commit: cut the next version" >&2
        exit 1
    fi
    "$SCRIPT" publish
    ;;
*)
    awk 'NR > 1 && !/^#/ { exit } NR > 1' "$SCRIPT" >&2
    exit 2
    ;;
esac
