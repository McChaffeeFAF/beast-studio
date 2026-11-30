#!/usr/bin/env python3
"""Regenerates the downscaled brand art in brand/icons and brand/lyric.

Reads only from the artist's kid-edition source folder (never modifies it) and writes
brand/icons/beast-studio-{16,32,48,64,128,256}.png, brand/icons/beast-studio.ico,
brand/lyric/splash.png and brand/lyric/about.png.  Needs Pillow:  python brand/build.py [SRC]
"""
import io
import struct
import sys
from pathlib import Path

from PIL import Image

DEFAULT_SRC = Path(
    r"C:\Users\conno\OneDrive\Desktop\Claude Workshop\Beast Karaoke brand handoff"
    r"\from-astra-lyric\kid"
)
OUT = Path(__file__).resolve().parent
SIZES = (16, 32, 48, 64, 128, 256)


def rgba(path):
    return Image.open(path).convert("RGBA")


def shrink(im, size):
    return im.resize((size, size), Image.LANCZOS)


def trimmed(im):
    return im.crop(im.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox())


def fit_long_side(im, long_side):
    k = long_side / max(im.size)
    return im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)


def save_png(im, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    im.save(path, optimize=True)


def ico(entries):
    """A Windows .ico of PNG-compressed entries [(size, png bytes)]."""
    out = struct.pack("<HHH", 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    for size, png in entries:
        b = 0 if size >= 256 else size
        out += struct.pack("<BBBBHHII", b, b, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
    return out + b"".join(png for _, png in entries)


def main():
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_SRC
    checks = src / "icon-checks"
    master, small = rgba(src / "03-icon-master.png"), rgba(src / "04-icon-small.png")
    entries = []
    for size in SIZES:
        if size <= 48:
            # the small mark; the artist's native check where there is one
            native = checks / f"04-icon-small-{size}.png"
            im = rgba(native) if native.exists() else shrink(small, size)
        else:
            im = shrink(master, size)
        save_png(im, OUT / "icons" / f"beast-studio-{size}.png")
        buf = io.BytesIO()
        im.save(buf, "PNG", optimize=True)
        entries.append((size, buf.getvalue()))
    (OUT / "icons" / "beast-studio.ico").write_bytes(ico(entries))
    # Lyric: the notebook bust for the splash, a cheering expression for About
    save_png(fit_long_side(trimmed(rgba(src / "05-notebook-bust.png")), 640),
             OUT / "lyric" / "splash.png")
    save_png(fit_long_side(trimmed(rgba(src / "07-expression-cheering.png")), 256),
             OUT / "lyric" / "about.png")


if __name__ == "__main__":
    main()
