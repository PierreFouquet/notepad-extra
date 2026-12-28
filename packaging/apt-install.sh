#!/usr/bin/env bash
# Install packages on an Ubuntu runner without waiting for a server that does not answer
# (#559, ADR-0281). Only the two steps that ask a server are stopped and tried again, so
# nothing stops dpkg half-way. Run it as root: `timeout` cannot stop what `sudo` started.
#
# Usage: sudo bash packaging/apt-install.sh <package...>
set -euo pipefail

again="$(dirname "${BASH_SOURCE[0]}")/try-again.sh"
"$again" 15 300 apt-get update
"$again" 15 600 apt-get install -y --no-install-recommends --download-only "$@"
apt-get install -y --no-install-recommends --no-download "$@"
