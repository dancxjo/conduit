#!/bin/sh
set -eu
# This installer only selects a stopped durable Host release. Explicit service
# activation/Body admission and display setup remain separate owner operations.
bundle_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
exec python3 -I "$bundle_dir/install-linux-aarch64.py" "$@"
