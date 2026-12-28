"""Writes the fonts and logos of this folder as one C file, for each build of the screen.

Usage: embed.py <C file to write>"""

import pathlib
import sys

here = pathlib.Path(__file__).parent
out = ["/* Made by embed.py. */", "#include <stddef.h>", "#include <stdint.h>"]
for path in sorted([*here.glob("*.ttf"), *here.glob("*.bin")]):
    name = "asset_" + path.stem.replace("-", "_")
    data = path.read_bytes()
    out.append(f"const size_t {name}_size = {len(data)};")
    out.append(f"_Alignas(4) const uint8_t {name}[] = {{")
    out += [",".join(map(str, data[i : i + 32])) + "," for i in range(0, len(data), 32)]
    out.append("};")
pathlib.Path(sys.argv[1]).write_text("\n".join(out) + "\n")
