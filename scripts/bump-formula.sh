#!/bin/bash
# Points the Homebrew formula at a published release: rewrites its url, version and sha256.
#   scripts/bump-formula.sh v0.2.0 [FORMULA] [--sums FILE]
# FORMULA defaults to packaging/homebrew/clusia.rb. The checksum comes from the release's
# SHA256SUMS, downloaded from GitHub unless --sums names a local copy. Copy the result to the
# tap (rzorzal/homebrew-clusia, Formula/clusia.rb); the release workflow does it when the
# HOMEBREW_TAP_TOKEN secret is set.
set -euo pipefail

TARBALL="clusia-macos-universal.tar.gz"
RELEASES="https://github.com/rzorzal/clusia/releases/download"

die() { printf 'error: %s\n' "$*" >&2; exit "${2:-1}"; }

main() {
  local tag="" formula="" sums=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --sums) [ $# -ge 2 ] || die "--sums needs a file" 2; sums="$2"; shift ;;
      -*) die "unknown option: $1" 2 ;;
      *) if [ -z "$tag" ]; then tag="$1"; elif [ -z "$formula" ]; then formula="$1"; else die "too many arguments" 2; fi ;;
    esac
    shift
  done
  [ -n "$tag" ] || die "usage: scripts/bump-formula.sh vX.Y.Z [FORMULA] [--sums FILE]" 2
  [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.]+)?$ ]] || die "not a release tag: $tag" 2
  formula="${formula:-packaging/homebrew/clusia.rb}"
  [ -f "$formula" ] || die "no formula at $formula"
  local version="${tag#v}" url="$RELEASES/$tag/$TARBALL"

  TMP="$(mktemp -d "${TMPDIR:-/tmp}/bump-formula.XXXXXX")"
  trap 'rm -rf "$TMP"' EXIT
  local tmp="$TMP"
  if [ -z "$sums" ]; then
    sums="$tmp/SHA256SUMS"
    curl -fsSL --proto '=https' --tlsv1.2 -o "$sums" "$RELEASES/$tag/SHA256SUMS" \
      || die "cannot download the SHA256SUMS of $tag; is the release published?"
  fi
  local sha
  sha="$(awk -v f="$TARBALL" '$2 == f || $2 == "*" f { print $1 }' "$sums")"
  [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || die "no SHA-256 for $TARBALL in $sums"

  # Only the top-level stable lines (two spaces of indent); the head block keeps its git url.
  sed -E \
    -e "s|^  url \"https://github.com/rzorzal/clusia/releases/download/[^\"]*\"|  url \"$url\"|" \
    -e "s|^  version \"[^\"]*\"|  version \"$version\"|" \
    -e "s|^  sha256 \"[0-9a-f]*\"|  sha256 \"$sha\"|" \
    "$formula" > "$tmp/formula.rb"
  grep -q "^  url \"$url\"" "$tmp/formula.rb" || die "the formula has no release url line to update"
  grep -q "^  sha256 \"$sha\"" "$tmp/formula.rb" || die "the formula has no sha256 line to update"
  cat "$tmp/formula.rb" > "$formula"
  printf 'Updated %s to %s (sha256 %s)\n' "$formula" "$tag" "$sha"
}

main "$@"
