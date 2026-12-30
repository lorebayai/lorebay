#!/usr/bin/env bash
set -euo pipefail

exec bash ci/docs/gen-all.sh --check
