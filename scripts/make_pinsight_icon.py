# -*- coding: utf-8 -*-
"""Generate the PinSight app icon set (v9 — Claude-warm viewfinder).

v9 replaces the paper-cut mantis with a bold, minimal viewfinder glyph:
four rounded capture brackets wrapped around a lens ring. This reads as
"screenshot" at any size and matches the flat, single-accent look of modern
developer-tool icons. Palette is warm terracotta on cream, in the spirit of
Claude's visual language.

No external artwork is required: everything is drawn procedurally at 1024px
and downsampled. Small sizes (<=32px) use a simplified silhouette variant so
the viewfinder stays legible in the tray.

Outputs: assets/icon.png, assets/icon.ico, assets/tray.ico,
assets/icon_glyph.png. The .ico files are written as classic BMP/DIB entries
because the Windows runtime reads them via CreateIconFromResourceEx, which
rejects PNG-compressed ICO entries.

Glyph polarity for the white tray style: the plate is dark (lum ~115) and the
marks are cream (lum ~250), so src/app.rs keeps the bright marks as white.
"""

import os
import struct

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.normpath(os.path.join(HERE, "..", "assets"))

S = 1024  # master canvas; every output is box/lanczos-filtered from this

CREAM = (255, 250, 242, 255)    # marks on the plate
PLATE_TOP = (201, 104, 63, 255)   # terracotta, top
PLATE_BOT = (170, 78, 45, 255)    # terracotta, bottom
RIM = (226, 150, 116, 255)        # subtle plate rim
SIL = (255, 250, 242, 255)        # small-size silhouette marks


def squircle(radius_ratio=0.225):
    m = Image.new("L", (S, S), 0)
    ImageDraw.Draw(m).rounded_rectangle(
        [0, 0, S - 1, S - 1], radius=int(S * radius_ratio), fill=255)
    return m


def plate():
    gradient = Image.composite(
        Image.new("RGBA", (S, S), PLATE_BOT),
        Image.new("RGBA", (S, S), PLATE_TOP),
        Image.linear_gradient("L").resize((S, S)),
    )
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(gradient, (0, 0), squircle())
    rim_w = max(3, int(S * 0.006))
    ImageDraw.Draw(out).rounded_rectangle(
        [rim_w * 2, rim_w * 2, S - 1 - rim_w * 2, S - 1 - rim_w * 2],
        radius=int(S * 0.215), outline=RIM, width=rim_w)
    return out


def capsule(d, p1, p2, width, fill):
    d.line([p1, p2], fill=fill, width=width)
    r = width / 2
    for x, y in (p1, p2):
        d.ellipse([x - r, y - r, x + r, y + r], fill=fill)


def draw_glyph(d, margin=0.24, length=0.30, stroke=0.078, solid=False):
    """Four rounded capture brackets + a centred lens ring."""
    a, b = int(S * margin), int(S * (1 - margin))
    ln, w = int(S * length), int(S * stroke)
    fill = SIL if solid else CREAM
    for x, sx in ((a, 1), (b, -1)):
        for y, sy in ((a, 1), (b, -1)):
            capsule(d, (x, y), (x + sx * ln, y), w, fill)
            capsule(d, (x, y), (x, y + sy * ln), w, fill)
    cx = cy = S // 2
    R = int(S * (0.164 if solid else 0.155))
    ring = int(S * (0.078 if solid else 0.070))
    d.ellipse([cx - R, cy - R, cx + R, cy + R], outline=fill, width=ring)
    r = int(S * 0.05)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=fill)


def master():
    img = plate()
    draw_glyph(ImageDraw.Draw(img))
    return img


def master_small():
    """Simplified high-contrast variant for tray-sized icons (<= 32 px)."""
    img = plate()
    draw_glyph(ImageDraw.Draw(img), margin=0.22, length=0.31, stroke=0.092, solid=True)
    return img


def dib_entry(img):
    """One classic (BMP/DIB) icon image for CreateIconFromResourceEx."""
    w, h = img.size
    rgba = img.convert("RGBA")
    pixels = bytearray()
    for y in range(h - 1, -1, -1):
        for x in range(w):
            r_, g_, b_, a = rgba.getpixel((x, y))
            pixels += bytes((b_, g_, r_, a))
    mask = bytes(((w + 31) // 32) * 4 * h)
    header = struct.pack(
        "<IiiHHIIiiII",
        40, w, h * 2, 1, 32, 0,
        len(pixels) + len(mask), 0, 0, 0, 0,
    )
    return header + bytes(pixels) + mask


def write_ico(path, images):
    entries = []
    offset = 6 + 16 * len(images)
    data = bytearray()
    for img in images:
        entry = dib_entry(img)
        w, h = img.size
        entries.append(struct.pack(
            "<BBBBHHII",
            w if w < 256 else 0, h if h < 256 else 0,
            0, 0, 1, 32, len(entry), offset,
        ))
        data += entry
        offset += len(entry)
    with open(path, "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, len(images)) + b"".join(entries) + bytes(data))


def build():
    m = master()
    ms = master_small()

    def at(s, small=False):
        return (ms if small else m).resize((s, s), Image.LANCZOS)

    m.resize((512, 512), Image.LANCZOS).save(os.path.join(ASSETS, "icon.png"))
    # source for the white tray glyph: high-contrast silhouette thresholds cleanly
    ms.resize((64, 64), Image.LANCZOS).save(os.path.join(ASSETS, "icon_glyph.png"))
    write_ico(os.path.join(ASSETS, "icon.ico"),
              [at(s, small=True) for s in (16, 24, 32)]
              + [at(s) for s in (48, 64, 128, 256)])
    write_ico(os.path.join(ASSETS, "tray.ico"),
              [at(s, small=True) for s in (16, 20, 24, 32)])
    print("icon.png / icon.ico / tray.ico / icon_glyph.png written to", ASSETS)


if __name__ == "__main__":
    build()
