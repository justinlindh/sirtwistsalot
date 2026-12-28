#!/bin/bash
# Makes the fonts and logos in this folder, from Archivo and docs/images/name-plate.svg. The results are kept
# in git, so this is only needed to change them.
set -euo pipefail

cd "$(dirname "$0")/../../.."
engine=${ENGINE:-$(command -v podman || command -v docker)}
image=docker.io/library/python:3.13-bookworm@sha256:3856e3e7bf4d0ba061501a84ed2eb0d429663307c0f54f191dc4de03c7081c3e
"$engine" run --rm --security-opt label=disable \
    --volume "$PWD/screen/ui/assets:/assets" --volume "$PWD/docs/images:/images:ro" "$image" sh -euc '
        pip --quiet --disable-pip-version-check install --root-user-action=ignore \
            fonttools==4.63.0 brotli==1.2.0 cairosvg==2.8.2 pillow==12.0.0
        python /assets/make.py /images/name-plate.svg /assets'
