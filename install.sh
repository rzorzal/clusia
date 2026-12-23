#!/bin/bash
# Installs or updates Clusia on this Mac and opens it:
#   curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash
# Options: --version VERSION  --from-source  --no-brew  --dry-run  --no-open  --ref REF
# (env: CLUSIA_VERSION, CLUSIA_FROM_SOURCE, CLUSIA_NO_BREW, CLUSIA_DRY_RUN, CLUSIA_NO_OPEN,
# CLUSIA_REF). It never asks for a password itself and leaves your Clusia data alone.
#
# By default it downloads the prebuilt binaries of the latest release, checks them against the
# release's SHA256SUMS and installs them. --version picks a release instead: `latest`, or a
# version such as 0.1.1 or v0.1.1:
#   curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash -s -- --version 0.1.1 Those binaries carry an ad-hoc signature, not an Apple
# Developer ID, so the script removes the com.apple.quarantine attribute from the files it has
# just downloaded and verified, and from nothing else. Without a release, or with
# --from-source, --no-brew or --ref, it builds from source as before; a release asked for by
# --version that does not exist stops the script instead.
#
# Everything lives inside functions and `main` runs on the last line, so a download that is
# cut short runs nothing.
set -euo pipefail

REPO="https://github.com/rzorzal/clusia.git"
RELEASES_BASE="https://github.com/rzorzal/clusia/releases"
TARBALL="clusia-macos-universal.tar.gz"

say() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$1" >&2; exit "${2:-1}"; }

# Runs a command, or only prints it under --dry-run.
run() {
  if [ -n "$DRY_RUN" ]; then
    printf '+'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

# Homebrew builds Clusia and its dependencies; `clusia install` then does the rest.
install_with_brew() {
  if brew list --formula clusia >/dev/null 2>&1; then
    say "Updating Clúsia with Homebrew"
    run brew upgrade --fetch-HEAD clusia
  else
    say "Building Clúsia with Homebrew (about 5 minutes)..."
    run brew install --HEAD rzorzal/clusia/clusia
  fi
  BREW=1
  # Bare `brew --prefix` works before the formula exists, which a dry run needs;
  # opt/clusia is the stable link Homebrew keeps to the installed version.
  FROM="$(brew --prefix)/opt/clusia/libexec/bin"
}

install_build_tools() {
  if ! xcode-select -p >/dev/null 2>&1; then
    say "Installing the Xcode command line tools"
    run xcode-select --install || true
    [ -n "$DRY_RUN" ] || die "finish the Xcode command line tools install in the window that opened, then run me again"
  fi
  if ! command -v cargo >/dev/null 2>&1; then
    say "Installing Rust with rustup"
    if [ -n "$DRY_RUN" ]; then
      echo "+ curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal"
    else
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
      # rustup puts cargo in ~/.cargo/bin, which this shell does not have on PATH yet.
      # shellcheck disable=SC1091
      . "$HOME/.cargo/env"
    fi
  fi
}

build_directly() {
  install_build_tools
  if command -v cargo >/dev/null 2>&1 && ! command -v rustup >/dev/null 2>&1; then
    say "Building with the cargo on PATH; Clúsia needs Rust 1.95 or newer"
  fi
  local src="<temp dir>"
  if [ -z "$DRY_RUN" ]; then
    temp_dir
    src="$TMP/src"
  fi
  say "Building Clúsia (about 5 minutes)..."
  run git clone --depth 1 --branch "$REF" "$REPO" "$src"
  if [ -n "$DRY_RUN" ]; then
    echo "+ (cd $src && cargo build --release)"
  else
    (cd "$src" && cargo build --release)
  fi
  FROM="$src/target/release"
}

# Makes the temporary folder once; a dry run only names it.
temp_dir() {
  if [ -z "$TMP" ]; then
    TMP="$(mktemp -d "${TMPDIR:-/tmp}/clusia.XXXXXX")" || die "cannot create a temporary folder"
  fi
}

fetch() {
  curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1"
}

# The tag to download: `latest`, or vX.Y.Z from X.Y.Z or vX.Y.Z. Anything else is refused.
release_tag() {
  case "$1" in
    latest) echo latest ;;
    *)
      [[ "$1" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.]+)?$ ]] \
        || die "not a version: $1 (use latest, or a version such as 0.1.1)" 2
      echo "v${1#v}" ;;
  esac
}

# The prebuilt binaries of the release VERSION names. Returns 1, having changed nothing, when
# the latest release is wanted and there is none, so the caller can build from source instead.
# A version asked for by name that does not exist stops the script.
install_release() {
  local what="the latest Clúsia release"
  if [ "$VERSION" = latest ]; then
    RELEASES="$RELEASES_BASE/latest/download"
  else
    RELEASES="$RELEASES_BASE/download/$VERSION"
    what="Clúsia $VERSION"
  fi
  if [ -n "$DRY_RUN" ]; then
    if [ "$VERSION" = latest ]; then
      say "Downloading $what (or building from source when there is none)"
    else
      say "Downloading $what"
    fi
    echo "+ curl -fsSL $RELEASES/SHA256SUMS $RELEASES/$TARBALL"
    echo "+ shasum -a 256 $TARBALL   # must match SHA256SUMS"
    echo "+ tar -xzf $TARBALL && xattr -dr com.apple.quarantine <the extracted folder>"
    FROM="<temp dir>/clusia"
    return 0
  fi
  case "$(uname -m)" in
    arm64|x86_64) ;;
    *)
      [ "$VERSION" = latest ] || die "Clúsia $VERSION has no prebuilt binaries for $(uname -m)"
      say "No prebuilt binaries for $(uname -m)"; return 1 ;;
  esac
  temp_dir
  if ! fetch "$RELEASES/SHA256SUMS" "$TMP/SHA256SUMS" 2>/dev/null; then
    [ "$VERSION" = latest ] \
      || die "there is no Clúsia $VERSION release to download (see $RELEASES_BASE)"
    say "No Clúsia release to download yet; building from source instead"
    return 1
  fi
  local want got
  want="$(awk -v f="$TARBALL" '$2 == f || $2 == "*" f { print $1 }' "$TMP/SHA256SUMS")"
  [ -n "$want" ] || die "the release's SHA256SUMS has no line for $TARBALL"
  say "Downloading $what"
  fetch "$RELEASES/$TARBALL" "$TMP/$TARBALL" || die "cannot download $RELEASES/$TARBALL"
  got="$(shasum -a 256 "$TMP/$TARBALL" | awk '{ print $1 }')"
  [ "$got" = "$want" ] || die "$TARBALL does not match its SHA-256 in SHA256SUMS (got $got); nothing was installed"
  # This function runs as a condition, where `set -e` does not apply: every step checks itself.
  mkdir "$TMP/clusia" || die "cannot create $TMP/clusia"
  tar -xzf "$TMP/$TARBALL" -C "$TMP/clusia" --strip-components 1 || die "cannot unpack $TARBALL"
  # The binaries are signed ad hoc, without an Apple Developer ID, so Gatekeeper would refuse
  # them while they carry the quarantine flag. Only the files just verified above lose it.
  xattr -dr com.apple.quarantine "$TMP/clusia" 2>/dev/null || true
  [ -x "$TMP/clusia/clusia" ] || die "the release has no clusia program"
  FROM="$TMP/clusia"
}

main() {
  DRY_RUN="${CLUSIA_DRY_RUN:-}"
  local no_brew="${CLUSIA_NO_BREW:-}" no_open="${CLUSIA_NO_OPEN:-}"
  local from_source="${CLUSIA_FROM_SOURCE:-}" version="${CLUSIA_VERSION:-latest}"
  # A branch or tag to build, or a build without Homebrew, can only come from source.
  [ -z "${CLUSIA_REF:-}${no_brew}" ] || from_source=1
  REF="${CLUSIA_REF:-main}"
  TMP=""
  FROM=""
  BREW=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --from-source) from_source=1 ;;
      --no-brew) no_brew=1; from_source=1 ;;
      --dry-run) DRY_RUN=1 ;;
      --no-open) no_open=1 ;;
      --ref) [ $# -ge 2 ] || die "--ref needs a branch or tag" 2; REF="$2"; from_source=1; shift ;;
      --version) [ $# -ge 2 ] || die "--version needs latest or a version such as 0.1.1" 2; version="$2"; shift ;;
      *) die "unknown option: $1 (use --version VERSION, --from-source, --no-brew, --dry-run, --no-open or --ref REF)" 2 ;;
    esac
    shift
  done
  VERSION="$(release_tag "$version")" || exit 2
  # A named release is downloaded; building a version from source is what --ref is for.
  if [ "$VERSION" != latest ] && [ -n "$from_source" ]; then
    die "--version downloads a release; to build $VERSION from source, use --ref $VERSION instead" 2
  fi

  [ "$(uname -s)" = "Darwin" ] || die "Clúsia is macOS only"
  trap '[ -z "$TMP" ] || rm -rf "$TMP"' EXIT

  if [ -n "$from_source" ] || ! install_release; then
    if [ -z "$no_brew" ] && command -v brew >/dev/null 2>&1; then
      install_with_brew
    else
      build_directly
    fi
  fi

  say "Installing Clúsia.app, the login agent and the clusia command"
  # The folder is chosen here, not by `clusia install`, so `open` gets the very bundle
  # that was just written instead of whichever app LaunchServices calls "Clusia".
  local apps=/Applications
  [ -w "$apps" ] || apps="$HOME/Applications"
  run "$FROM/clusia" install --from "$FROM" --applications "$apps"
  [ -n "$no_open" ] || run open "$apps/Clusia.app"

  if [ -n "$DRY_RUN" ]; then
    say "Dry run: nothing was changed."
    return
  fi
  say "Done. Clusia.app is in $apps."
  if [ -n "$BREW" ]; then
    say "To remove it: clusia uninstall, then brew uninstall clusia"
  else
    say "To remove it: clusia uninstall"
  fi
  say "Run this command again any time to update."
}

main "$@"
