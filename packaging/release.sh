#!/bin/sh
# sendoff checks a universal binary, then publishes separate Mac archives
# from the same build on this repository's GitHub release.
set -eu
cd "$(dirname "$0")/.."
ROOT=$PWD

NAME=hostvitals
REPO=sunfmin/hostvitals
TAP=sunfmin/homebrew-tap
ARCHES="arm64 x86_64"

usage() {
    echo "usage: release.sh build vX.Y.Z OUT | publish vX.Y.Z OUT NOTES | doctor | desc | when | dry-run vX.Y.Z" >&2
    exit 2
}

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

# The publisher fills the two placeholders in each architecture's block.
formula() {
    desc=$(desc)
    marks=$(audience)
    cat <<FORMULA
class Hostvitals < Formula$marks
  desc "$desc"
  homepage "https://github.com/$REPO"
  version "$1"
  license "MIT"

  depends_on :macos

  on_arm do
    url "@URL@"
    sha256 "@SHA256@"
  end
  on_intel do
    url "@URL@"
    sha256 "@SHA256@"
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

# Check both slices before joining them for sendoff.
check_binary() {
    built=$2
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
    if [ "$said" != "$NAME $version" ]; then
        echo "release: $built --version says '$said', expected '$NAME $version'" >&2
        exit 1
    fi
}

# Every release binary must be runnable here, including Intel under Rosetta.
doctor() {
    if [ "$(uname -s)" != Darwin ]; then
        echo "release: build on an Apple Silicon Mac with Rosetta; this host is $(uname -s)" >&2
        exit 1
    fi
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
doctor)
    stable
    doctor
    echo 'release: this Mac builds and runs both macOS architectures'
    ;;
build)
    [ "$#" = 3 ] || usage
    stable
    version=$(metadata ".packages[] | select(.name == \"$NAME\") | .version")
    [ "$2" = "v$version" ] || {
        echo "release: Cargo.toml builds v$version, requested $2" >&2
        exit 1
    }
    out=$3
    mkdir -p "$out"
    formula "$version" >"$out/$NAME.rb"
    ruby -c "$out/$NAME.rb" >/dev/null
    doctor
    target_directory=$(metadata .target_directory) || {
        echo "release: cargo metadata reports no target directory: cargo metadata --format-version 1 --no-deps" >&2
        exit 1
    }
    set --
    for architecture in $ARCHES; do
        rust_target=$(target "$architecture")
        HOSTVITALS_RELEASE=1 cargo build --release --locked --offline -p "$NAME" --target "$rust_target"
        binary=$target_directory/$rust_target/release/$NAME
        check_binary "$architecture" "$binary"
        set -- "$@" "$binary"
    done
    lipo -create -output "$out/$NAME" "$@"
    ;;
desc)
    stable
    desc
    ;;
when)
    when
    ;;
dry-run)
    [ "$#" = 2 ] || usage
    stable
    formula "${2#v}"
    ;;
publish)
    [ "$#" = 4 ] || usage
    tag=$2 version=${2#v} out=$3 notes=$4
    [ "$tag" = "v$version" ] || usage
    [ -f "$notes" ] || usage
    if [ "$("$out/$NAME" --version)" != "$NAME $version" ] ||
        ! grep -Fxq "  version \"$version\"" "$out/$NAME.rb"; then
        echo "release: expected the $NAME $version build and formula in $out" >&2
        exit 1
    fi

    # Preserve the two native downloads and the formula's arm64, x86_64 order.
    set --
    for architecture in $ARCHES; do
        archive=$NAME-$version-macos-$architecture.tar.gz
        mkdir -p "$out/$architecture"
        lipo "$out/$NAME" -thin "$architecture" -output "$out/$architecture/$NAME"
        COPYFILE_DISABLE=1 tar -czf "$out/$archive" --no-xattrs -C "$out/$architecture" "$NAME"
        (cd "$out" && shasum -a 256 "$archive")
        set -- "$@" "$out/$archive"
    done >"$out/SHA256SUMS"

    tap=$(mktemp -d)
    trap 'rm -rf "$tap"' EXIT
    gh repo clone "$TAP" "$tap" -- --quiet --depth 1
    mkdir -p "$tap/Formula"
    formula=$tap/Formula/$NAME.rb
    awk -v base="https://github.com/$REPO/releases/download/$tag/" '
        NR == FNR { sha[NR] = $1; file[NR] = $2; next }
        /url "@URL@"/ { sub(/@URL@/, base file[++i]) }
        /sha256 "@SHA256@"/ { sub(/@SHA256@/, sha[i]) }
        { print }
    ' "$out/SHA256SUMS" "$out/$NAME.rb" >"$formula"
    ruby -c "$formula" >/dev/null
    git -C "$tap" add "Formula/$NAME.rb"
    git -C "$tap" commit --quiet -m "$NAME $version"
    gh release create "$tag" -R "$REPO" --verify-tag --title "$NAME $version" \
        --notes-file "$notes" "$@" "$out/SHA256SUMS" "$formula"
    git -C "$tap" push --quiet origin HEAD
    ;;
*) usage ;;
esac
