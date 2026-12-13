"""Draws ImageView's app icon: two stacked photo cards, the front one with a sun and two green
hills, flat and with no outline. The gap between the cards is cut out (transparent), so the icon
reads on light and dark backgrounds alike.

Writes assets/app.ico (16 to 256 px, for Windows) and assets/app.png (256 px, for the window and
Linux). Usage: python tools/make_app_icon.py   (needs Pillow)
"""

from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
S = 4  # drawn at 4x, then scaled down for smooth edges
N = 256 * S

FRONT_CARD = (238, 241, 244)
BACK_CARD = (208, 216, 224)
SUN = (255, 193, 7)
LIGHT_HILL = (76, 175, 80)
DARK_HILL = (56, 142, 60)


def u(v):
    return int(round(v * S))


def card_mask(box, radius):
    m = Image.new("L", (N, N), 0)
    ImageDraw.Draw(m).rounded_rectangle([u(v) for v in box], radius=u(radius), fill=255)
    return m


def rounded_polygon(points, roundness):
    """A polygon mask whose sharp tips are rounded (blur, then threshold)."""
    m = Image.new("L", (N, N), 0)
    ImageDraw.Draw(m).polygon([(u(x), u(y)) for x, y in points], fill=255)
    return m.filter(ImageFilter.GaussianBlur(u(roundness))).point(lambda a: 255 if a > 128 else 0)


def fill(mask, colour):
    layer = Image.new("RGBA", (N, N), colour + (255,))
    layer.putalpha(mask)
    return layer


def draw() -> Image.Image:
    front = (64, 30, 240, 172)
    front_mask = card_mask(front, 30)

    # The back card: the same card, moved down-left and turned, peeking out at the bottom left.
    back = card_mask((front[0] - 22, front[1] + 34, front[2] - 22, front[3] + 34), 30)
    back = back.rotate(-16, resample=Image.BICUBIC, center=(u(140), u(140)))
    # The gap between the cards: the front card grown by a margin, cut out of the back card.
    gap = front_mask.filter(ImageFilter.MaxFilter(u(9) | 1))
    back = ImageChops.subtract(back, gap)

    art = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    art.alpha_composite(fill(back, BACK_CARD))
    art.alpha_composite(fill(front_mask, FRONT_CARD))

    # Sun, top left of the picture.
    sun = Image.new("L", (N, N), 0)
    ImageDraw.Draw(sun).ellipse([u(104 - 17), u(70 - 17), u(104 + 17), u(70 + 17)], fill=255)
    art.alpha_composite(fill(sun, SUN))

    # Hills, clipped to the card: the darker one behind on the right, the lighter one in front.
    dark = rounded_polygon([(96, 200), (186, 92), (276, 200)], 5)
    light = rounded_polygon([(44, 196), (122, 110), (200, 196)], 5)
    art.alpha_composite(fill(ImageChops.multiply(dark, front_mask), DARK_HILL))
    art.alpha_composite(fill(ImageChops.multiply(light, front_mask), LIGHT_HILL))
    return art.resize((256, 256), Image.LANCZOS)


def main() -> None:
    icon = draw()
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    frames = [icon.resize((s, s), Image.LANCZOS) for s in sizes]
    frames[-1].save(ROOT / "assets" / "app.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    icon.save(ROOT / "assets" / "app.png", optimize=True)
    print("wrote assets/app.ico and assets/app.png")


if __name__ == "__main__":
    main()
