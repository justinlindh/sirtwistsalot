#!/bin/bash
# Builds the package for the Pi in a container. The last line printed is its path.
# Set ENGINE to podman or docker to choose one.
set -euo pipefail

cd "$(dirname "$0")/.."
engine=${ENGINE:-$(command -v podman || command -v docker || true)}
if [ -z "$engine" ]; then
    echo "Podman or Docker is needed. Install one of them, then try again." >&2
    exit 1
fi

# Each commit counts as newer than the one before.
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
version="$version+$(git rev-list --count HEAD).g$(git rev-parse --short HEAD)"
if [ -n "$(git status --porcelain)" ]; then
    version="$version.changed"
fi

work=$PWD/target/deploy
mkdir -p "$work"
# In Podman without root, root inside is the user outside. In Docker it's the real root.
as=()
if ! "$engine" --version | grep -qi podman; then
    as=(--user "$(id -u):$(id -g)")
fi

"$engine" build --tag localhost/sirtwist-build deploy/container
"$engine" run --rm "${as[@]}" --security-opt label=disable --env VERSION="$version" \
    --volume "$PWD:/src:ro" --volume "$work:/work" \
    localhost/sirtwist-build bash /src/deploy/container/package.sh

package=$work/package/sirtwist_${version}_arm64.deb
test -s "$package"
echo "$package"
