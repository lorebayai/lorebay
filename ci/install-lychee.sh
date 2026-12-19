#!/usr/bin/env bash
set -euo pipefail

version=0.24.2
name=lychee-x86_64-unknown-linux-gnu
sha256=1f4e0ef7f6554a6ed33dd7ac144fb2e1bbed98598e7af973042fc5cd43951c9a
destination="$RUNNER_TEMP/lychee"

mkdir -p "$destination"
curl -fsSL --retry 3 --retry-all-errors -o "$destination/$name.tar.gz" \
  "https://github.com/lycheeverse/lychee/releases/download/lychee-v$version/$name.tar.gz"
sha256sum -c - <<<"$sha256  $destination/$name.tar.gz"
tar -xzf "$destination/$name.tar.gz" -C "$destination" --strip-components=1 "$name/lychee"
printf '%s\n' "$destination" >>"$GITHUB_PATH"
