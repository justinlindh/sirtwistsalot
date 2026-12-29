"""Cuts two fonts out of Archivo, and draws the logo in two sizes. Run by make.sh."""

import hashlib
import io
import struct
import sys
import tarfile
import tempfile
import urllib.request

import cairosvg
from fontTools import merge, subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from PIL import Image, ImageDraw

ARCHIVO = "https://registry.npmjs.org/@fontsource-variable/archivo/-/archivo-6.0.1.tgz"
ARCHIVO_SHA512 = "7b6f16b7e9e08ad0045cb27bd6b868b8f753b99c7d34f0fbacdf233b0124e18e69b5bedd9179e72ba8ec537b46a0df07706885481892c0fb56e142fb0901f25f"

# What `push` in crates/server/src/screen/text.rs lets through. The dash stands for a missing time.
LETTERS = [*range(0x20, 0x7F), *range(0xA0, 0x180), 0x1A0, 0x1A1, 0x1AF, 0x1B0, *range(0x218, 0x21C)]
LETTERS += [*range(0x1EA0, 0x1EFA), 0x2013, 0x2026]
# The package has a file for each of these.
SCRIPTS = ["latin", "latin-ext", "vietnamese"]
# Weight and width, as on the web page.
FONTS = {"text.ttf": (550, 100), "wide.ttf": (760, 118)}

GROUND = "#1a1917"
INK = "#f3eee4"
PLATE = "#1d2127"
LOGOS = {"logo-small.bin": 230, "logo-large.bin": 520}

LV_IMAGE_HEADER_MAGIC = 0x19
LV_COLOR_FORMAT_I8 = 0x0A


def make_part(woff2, weight, width, letters):
    font = TTFont(io.BytesIO(woff2))
    instancer.instantiateVariableFont(font, {"wght": weight, "wdth": width}, inplace=True)
    # Digits of equal width, so that a counting time stands still.
    for record in font["GSUB"].table.FeatureList.FeatureRecord:
        if record.FeatureTag == "tnum":
            for index in record.Feature.LookupListIndex:
                for table in font["GSUB"].table.LookupList.Lookup[index].SubTable:
                    swaps = getattr(table, "ExtSubTable", table).mapping
                    for cmap in font["cmap"].tables:
                        for code in range(ord("0"), ord("9") + 1):
                            if code in cmap.cmap:
                                cmap.cmap[code] = swaps.get(cmap.cmap[code], cmap.cmap[code])
    options = subset.Options(layout_features=["kern"], hinting=False, name_IDs=[0, 1, 2, 13, 14])
    cut = subset.Subsetter(options)
    cut.populate(unicodes=letters)
    cut.subset(font)
    font.flavor = None
    return font


def make_font(files, weight, width):
    """One font with all of LETTERS, each from the first file that has it."""
    missing = set(LETTERS)
    with tempfile.TemporaryDirectory() as folder:
        parts = []
        for number, woff2 in enumerate(files):
            letters = missing & set(TTFont(io.BytesIO(woff2)).getBestCmap())
            missing -= letters
            parts.append(f"{folder}/{number}.ttf")
            make_part(woff2, weight, width, letters).save(parts[-1])
        if missing:
            sys.exit(f"No file has {' '.join(map(chr, sorted(missing)))}")
        out = io.BytesIO()
        merge.Merger(merge.Options(drop_tables=["vhea", "vmtx"])).merge(parts).save(out)
        return out.getvalue()


def nearest(value, bits):
    """The nearest that a panel with this many bits per color can show, since LVGL only rounds down."""
    most = (1 << bits) - 1
    step = (value * most + 127) // 255
    return step << (8 - bits) | step >> (2 * bits - 8)


def make_logo(svg, width):
    """The plate with a light edge, as an LVGL image of 256 colors."""
    big = 4
    edge = max(2, round(width / 150))
    inner = width - 2 * edge
    plate = Image.open(io.BytesIO(cairosvg.svg2png(url=svg, output_width=inner * big)))
    height = round(plate.height / big) + 2 * edge
    picture = Image.new("RGB", (width * big, height * big), GROUND)
    draw = ImageDraw.Draw(picture)
    box = (0, 0, width * big - 1, height * big - 1)
    draw.rounded_rectangle(box, radius=width * big // 32, fill=PLATE, outline=INK, width=edge * big)
    picture.paste(plate, (edge * big, edge * big), plate)
    picture = picture.resize((width, height), Image.Resampling.LANCZOS).quantize(256, dither=Image.Dither.NONE)

    colors = picture.getpalette("RGB")
    colors += [0] * (256 * 3 - len(colors))
    header = struct.pack("<BBHHHHH", LV_IMAGE_HEADER_MAGIC, LV_COLOR_FORMAT_I8, 0, width, height, width, 0)
    palette = b""
    for r, g, b in zip(colors[::3], colors[1::3], colors[2::3]):
        palette += bytes([nearest(b, 5), nearest(g, 6), nearest(r, 5), 255])
    return header + palette + picture.tobytes()


def main(svg, folder):
    with urllib.request.urlopen(ARCHIVO) as answer:
        package = answer.read()
    if hashlib.sha512(package).hexdigest() != ARCHIVO_SHA512:
        sys.exit(f"Archivo has changed: {hashlib.sha512(package).hexdigest()}")
    with tarfile.open(fileobj=io.BytesIO(package)) as tar:
        parts = [tar.extractfile(f"package/files/archivo-{s}-wdth-normal.woff2").read() for s in SCRIPTS]
    files = {name: make_font(parts, *shape) for name, shape in FONTS.items()}
    files |= {name: make_logo(svg, width) for name, width in LOGOS.items()}
    for name, contents in files.items():
        with open(f"{folder}/{name}", "wb") as file:
            file.write(contents)
        print(name, len(contents))


main(*sys.argv[1:])
