#!/usr/bin/env bash
# Builds an installable Arch Linux package from a clean git archive.
set -euo pipefail

repo=$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/src-tauri/Cargo.toml" | head -1)
work=$(mktemp -d /tmp/app-config-manager-pkg.XXXXXX)
if [[ ${KEEP_WORK:-0} == 1 ]]; then
  echo "Work directory kept: $work"
else
  trap 'rm -rf "$work"' EXIT
fi

mkdir -p "$work/src"
git -C "$repo" archive --format=tar --prefix="app-config-manager-$version/" HEAD \
  | tar -x -C "$work/src"
cp "$repo/packaging/PKGBUILD" "$work/src/"
tar -C "$work/src" -czf "$work/src/app-config-manager-$version.tar.gz" "app-config-manager-$version"
rm -rf "$work/src/app-config-manager-$version"

cd "$work/src"
makepkg -f --nodeps --nocheck

cp app-config-manager-"$version"-1-x86_64.pkg.tar.zst "$repo/"
echo "Package written to $repo/app-config-manager-$version-1-x86_64.pkg.tar.zst"
