#!/usr/bin/env bash
# Install packages on an Ubuntu runner without waiting for a server that does not answer
# (#559, ADR-0281). Only what asks a server is stopped and tried again, so nothing stops dpkg
# half-way. The index and the download are one try, because `apt-get update` ends with 0 when
# it cannot reach a server. Run it as root: the KILL of `timeout` does not get through `sudo`,
# so a command under it that ignores TERM goes on.
#
# Usage: sudo bash packaging/apt-install.sh <package...>
set -euo pipefail

again="$(dirname "${BASH_SOURCE[0]}")/try-again.sh"
"$again" 15 1200 sh -c 'apt-get update && apt-get install -y --no-install-recommends --download-only "$@"' _ "$@"
apt-get install -y --no-install-recommends --no-download "$@"
