#!/usr/bin/env bash
# Creates or refreshes the GitHub release of a tag, like stella-sign's:
#
#   scripts/release/github.sh VERSION DIR
#
# DIR holds the files of scripts/release/files.txt (the names R2 and install.sh use). The release gets
# them with the version in the name (tramitedoc-agent-2.0.0-beta.2-macos-arm64, ...) plus SHA256SUMS.txt,
# the title "Tramitedoc Agent VERSION" and the CHANGELOG section of the version as notes. -alpha/-beta/-rc
# versions are pre-releases. Run again on an existing release, it replaces title, notes and files.
set -euo pipefail

VERSION="${1:?uso: github.sh VERSION DIR}"
DIR="${2:?falta DIR}"
VERSION="${VERSION#v}"
TAG="v$VERSION"
root="$(cd "$(dirname "$0")/../.." && pwd)"
# Explicit repository: the upload runs from a temporary folder outside the checkout.
export GH_REPO="${GH_REPO:-${GITHUB_REPOSITORY:-$(cd "$root" && gh repo view --json nameWithOwner -q .nameWithOwner)}}"
channel=
case "$VERSION" in *-*) channel='TRAMITEDOC_CHANNEL=beta ' ;; esac

# R2 name -> release name.
release_name() {
  case "$1" in
    tramitedoc-agent-windows-setup.exe) echo "tramitedoc-agent-$VERSION-windows-x64-setup.exe" ;;
    tramitedoc-agent.exe) echo "tramitedoc-agent-$VERSION-windows-x64.exe" ;;
    tramitedoc-agent-darwin-arm64) echo "tramitedoc-agent-$VERSION-macos-arm64" ;;
    tramitedoc-agent-darwin-amd64) echo "tramitedoc-agent-$VERSION-macos-x64" ;;
    tramitedoc-agent-linux-amd64) echo "tramitedoc-agent-$VERSION-linux-x64" ;;
    tramitedoc-agent-linux-arm64) echo "tramitedoc-agent-$VERSION-linux-arm64" ;;
    *) echo "::error::archivo sin nombre de release: $1" >&2; return 1 ;;
  esac
}

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
while IFS= read -r f; do
  [ -n "$f" ] || continue
  [ -f "$DIR/$f" ] || { echo "::error::falta $DIR/$f" >&2; exit 1; }
  cp "$DIR/$f" "$out/$(release_name "$f")"
done <"$root/scripts/release/files.txt"
(cd "$out" && sha256sum -- * >SHA256SUMS.txt && cat SHA256SUMS.txt)

# Notes: the version's CHANGELOG section (heading "## VERSION" or "## VERSION - date").
{
  awk -v v="$VERSION" '
    /^## / { if (on) exit; on = ($2 == v) ; next }
    on' "$root/docs/CHANGELOG.md" | sed -e '/./,$!d'
  printf '\n---\n\n'
  printf 'Instalar en macOS o Linux:\n\n```sh\ncurl -fsSL https://sign.stella.org.pe/install.sh | %sbash\n```\n\n' "$channel"
  printf 'En Windows, `tramitedoc-agent-%s-windows-x64-setup.exe`. Verificar las descargas con `SHA256SUMS.txt`.\n' "$VERSION"
} >"$out/NOTES.md"
grep -q . "$out/NOTES.md" || { echo "::error::CHANGELOG sin sección $VERSION" >&2; exit 1; }

flags=(--title "Tramitedoc Agent $VERSION" --notes-file "$out/NOTES.md")
case "$VERSION" in
  *-alpha.* | *-beta.* | *-rc.*) flags+=(--prerelease --latest=false) ;;
  *) flags+=(--latest) ;;
esac
if gh release view "$TAG" >/dev/null 2>&1; then
  gh release edit "$TAG" "${flags[@]}"
  # Files from an older layout (names without version) go away.
  gh release view "$TAG" --json assets -q '.assets[].name' | while IFS= read -r a; do
    [ -f "$out/$a" ] || gh release delete-asset "$TAG" "$a" --yes
  done
else
  gh release create "$TAG" --verify-tag "${flags[@]}"
fi
(cd "$out" && find . -maxdepth 1 -type f ! -name NOTES.md -print0 | xargs -0 gh release upload "$TAG" --clobber)
gh release view "$TAG" --json url -q .url
