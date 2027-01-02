#!/usr/bin/env bash
set -euo pipefail

python3 -B ci/docs/gen-settings.py "$@"
