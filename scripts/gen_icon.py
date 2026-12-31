#!/usr/bin/env python3
"""Generate the source app icon (app-icon.png) with Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SIZE = 1024


def rounded_mask(size: int, radius: int) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(mask)
    d.rounded_rectangle((0, 0, size - 1, size - 1), radius=radius, fill=255)
    return mask


def main() -> None:
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    # Warm paper tile
    bg = Image.new("RGBA", (SIZE, SIZE), (244, 237, 223, 255))
    draw = ImageDraw.Draw(bg)
    # subtle vertical paper gradient
    for y in range(SIZE):
        t = y / SIZE
        r = int(247 - 8 * t)
        g = int(240 - 10 * t)
        b = int(225 - 12 * t)
        draw.line([(0, y), (SIZE, y)], fill=(r, g, b, 255))
    # soft red halo
    halo = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    hd = ImageDraw.Draw(halo)
    hd.ellipse((140, 150, 884, 894), fill=(170, 59, 43, 38))
    halo = halo.filter(ImageFilter.GaussianBlur(60))
    bg = Image.alpha_composite(bg, halo)

    draw = ImageDraw.Draw(bg)
    # Vermilion seal
    seal_box = (212, 196, 812, 796)
    shadow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    sd.rounded_rectangle((seal_box[0] + 6, seal_box[1] + 18, seal_box[2] + 6, seal_box[3] + 18), radius=92, fill=(60, 35, 22, 70))
    shadow = shadow.filter(ImageFilter.GaussianBlur(22))
    bg = Image.alpha_composite(bg, shadow)
    draw = ImageDraw.Draw(bg)
    draw.rounded_rectangle(seal_box, radius=88, fill=(166, 56, 42, 255))
    # inner border
    draw.rounded_rectangle((seal_box[0] + 26, seal_box[1] + 26, seal_box[2] - 26, seal_box[3] - 26), radius=66, outline=(250, 236, 214, 150), width=8)

    # Pinyin "jiān" above the character, placed in the paper tile? Put a small note at top of tile.
    font_small = ImageFont.truetype(r"C:\Windows\Fonts\georgia.ttf", 108)
    font_big = ImageFont.truetype(r"C:\Windows\Fonts\simkai.ttf", 430)
    # jiān at top
    label = "jiān"
    bbox = draw.textbbox((0, 0), label, font=font_small)
    lw = bbox[2] - bbox[0]
    draw.text(((SIZE - lw) / 2 - bbox[0], 70), label, font=font_small, fill=(78, 65, 52, 255))

    # Main glyph 笺
    glyph = "笺"
    bbox = draw.textbbox((0, 0), glyph, font=font_big)
    gw, gh = bbox[2] - bbox[0], bbox[3] - bbox[1]
    gx = (SIZE - gw) / 2 - bbox[0]
    gy = 516 - gh / 2 - bbox[1]
    draw.text((gx, gy), glyph, font=font_big, fill=(252, 244, 229, 255))

    # apply rounded mask
    img.paste(bg, (0, 0), rounded_mask(SIZE, 220))
    out = ROOT / "app-icon.png"
    img.save(out)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
