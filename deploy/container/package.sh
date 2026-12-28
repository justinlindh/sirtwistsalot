#!/bin/bash
# Builds the package. Runs inside the container, with the project in /src and a folder to keep
# between builds in /work. VERSION is the package's version.
set -euo pipefail

export HOME=/work/home CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target
src=/work/src
arm=aarch64-unknown-linux-gnu
mkdir -p "$HOME" "$src"

rsync --archive --delete --exclude=/.git --exclude=/.claude --exclude=/target --exclude=/data \
    --exclude=node_modules --exclude=/web/dist /src/ "$src/"

cd "$src/web"
npm ci --no-audit --no-fund
npm run build
test -s dist/index.html

cd "$src"
touch crates/server/src/web.rs # Picks up the new page.
cargo build --locked --release --target "$arm" --bin sirtwist

# Made new each time, since a change to the solver may change them.
rm -rf /work/tables
cargo run --locked --release -p twist-solver --example tables -- /work/tables

rm -rf /work/package
mkdir -p /work/package/sirtwist
cd /work/package/sirtwist
cp -r "$src/deploy/debian" debian
cp "$src/deploy/files/"* "$CARGO_TARGET_DIR/$arm/release/sirtwist" /work/tables/solver-tables.bin .
cp "$src/LICENSE" debian/copyright
cat > debian/changelog <<EOF
sirtwist ($VERSION) trixie; urgency=medium

  * See https://github.com/justinlindh/sirtwistsalot

 -- Sir Twists-a-Lot <sirtwist@localhost>  $(date --rfc-email)
EOF
export DEB_BUILD_OPTIONS="noautodbgsym nocheck"
# The compilers aren't declared as needed, since they have done their work already.
dpkg-buildpackage --build=binary --host-arch arm64 --no-check-builddeps --unsigned-changes
