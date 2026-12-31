#!/bin/sh
# Installs the latest `wasmq` release for this system.
#
#   curl --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/wasmQ/wasmQ/main/install.sh | sh
#
# Options, as environment variables:
#   WASMQ_VERSION      a release tag such as v0.0.0-pre.c0b85b8 (default: the latest stable
#                      release, or the most recent pre-release while there is no stable one)
#   WASMQ_INSTALL_DIR  where to put the binary (default: $HOME/.local/bin)
#
# The download is checked against the SHA-256 published next to it. Nothing is installed if the
# check fails. There are no prebuilt binaries for Windows, Intel Macs or musl systems.

set -eu

REPO="wasmQ/wasmQ"
API="https://api.github.com/repos/$REPO"

say() { printf 'wasmq-install: %s\n' "$*" >&2; }
die() { say "error: $*"; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "'$1' is required but not found"; }

# Saves the URL's body to the file given as $2.
fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -fsSL -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget --https-only -q -O "$2" "$1"
    else
        die "'curl' or 'wget' is required"
    fi
}

# Prints the platform name used in the release assets.
platform() {
    os="$(uname -s)"
    arch="$(uname -m)"
    case "$arch" in
        x86_64 | amd64) arch="x64" ;;
        aarch64 | arm64) arch="arm64" ;;
        *) die "unsupported CPU architecture: $arch" ;;
    esac
    case "$os" in
        Linux)
            if ldd --version 2>&1 | grep -qi musl; then
                die "the Linux build needs glibc; this system uses musl (Alpine). Use the Docker image instead: ghcr.io/wasmq/wasmq"
            fi
            echo "linux-$arch"
            ;;
        Darwin)
            [ "$arch" = "arm64" ] || die "there is no prebuilt binary for Intel Macs. Use the Docker image instead: ghcr.io/wasmq/wasmq"
            echo "macos-$arch"
            ;;
        *) die "unsupported operating system: $os. Use the Docker image instead: ghcr.io/wasmq/wasmq" ;;
    esac
}

# Prints one JSON member per line, so the awk programs below do not depend on the API's layout.
# Quotes inside JSON strings are escaped, so release notes cannot pass for a member.
json_lines() { tr ',{}[]' '\n\n\n\n\n' <"$1" | sed 's/^[[:space:]]*//'; }

# Prints the tag to install. Uses $1 as a scratch file.
latest_tag() {
    # /releases/latest covers stable releases only, and is a 404 while there are none.
    if fetch "$API/releases/latest" "$1" 2>/dev/null; then
        json_lines "$1" | awk -F '"' '$2 == "tag_name" { print $4; exit }'
        return
    fi
    fetch "$API/releases?per_page=100" "$1" \
        || die "cannot list the releases (GitHub API rate limit?). Set WASMQ_VERSION to a tag"
    # The API does not list pre-releases by publication date, so compare the dates here.
    json_lines "$1" | awk -F '"' '
        $2 == "tag_name" { tag = $4 }
        $2 == "published_at" && $4 > newest { newest = $4; latest = tag }
        END { print latest }
    '
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        die "'sha256sum' or 'shasum' is required to check the download"
    fi
}

main() {
    need uname
    need tar
    need mktemp
    need awk

    platform="$(platform)"
    dest="${WASMQ_INSTALL_DIR:-$HOME/.local/bin}"

    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM

    tag="${WASMQ_VERSION:-$(latest_tag "$tmp/releases.json")}"
    case "$tag" in v[0-9]*) ;; *) die "unexpected release tag: '$tag'" ;; esac

    name="wasmq-${tag}-${platform}"
    url="https://github.com/$REPO/releases/download/$tag/$name.tar.gz"

    say "downloading $name"
    fetch "$url" "$tmp/$name.tar.gz" || die "cannot download $url"
    fetch "$url.sha256" "$tmp/$name.tar.gz.sha256" \
        || die "cannot download the checksum $url.sha256 (older releases do not have one)"

    expected="$(cut -d ' ' -f 1 "$tmp/$name.tar.gz.sha256")"
    actual="$(sha256_of "$tmp/$name.tar.gz")"
    [ -n "$expected" ] && [ "$expected" = "$actual" ] || die "checksum mismatch: expected '$expected', got '$actual'"

    # The archive holds a single file, named after the archive.
    tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
    [ -f "$tmp/$name" ] || die "the archive has no '$name' binary"

    mkdir -p "$dest"
    # Copy beside the target, then rename: an interrupted install never leaves a partial binary.
    cp "$tmp/$name" "$dest/.wasmq.new"
    chmod 755 "$dest/.wasmq.new"
    mv -f "$dest/.wasmq.new" "$dest/wasmq"

    say "installed wasmq $tag to $dest/wasmq"
    case ":$PATH:" in
        *":$dest:"*) ;;
        *) say "add $dest to your PATH, for example: export PATH=\"$dest:\$PATH\"" ;;
    esac
}

# Everything runs from one call at the end, so a download cut short cannot run half a script.
main "$@"
