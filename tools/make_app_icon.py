"""Draws ImageView's app icon: two stacked photo cards, the front one with a sun and two green
hills, flat, each card with a thick black outline (16 to 24 px: the front card alone, which
is all that stays legible there). The gap between the cards is cut out
(transparent), so the icon reads on light and dark backgrounds alike.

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
OUTLINE = (0, 0, 0)
OUTLINE_WIDTH = 9  # at 256 px, drawn inside each card's edge so the gap between them stays open
# The outline is at least this many pixels wide at every size: thinner, it smears into grey.
MIN_OUTLINE_PX = 1.25
# At this size and below there is no room for the back card: the front card alone fills the icon.
SINGLE_CARD_MAX = 24
# The square around the front card that the single-card icon shows.
SINGLE_CROP = (60, 9, 244, 193)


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


def grow(box, by):
    return (box[0] - by, box[1] - by, box[2] + by, box[3] + by)


def fill(mask, colour):
    layer = Image.new("RGBA", (N, N), colour + (255,))
    layer.putalpha(mask)
    return layer


def draw(size: int = 256) -> Image.Image:
    """The icon at `size` pixels. Small sizes get a wider outline (relative to the drawing), so
    it stays a crisp dark line once scaled down."""
    single = size <= SINGLE_CARD_MAX
    shown = SINGLE_CROP[2] - SINGLE_CROP[0] if single else 256  # drawing units across the icon
    outline = max(OUTLINE_WIDTH, MIN_OUTLINE_PX * shown / size)
    front, radius, gap_margin = (64, 30, 240, 172), 30, 4.5
    front_mask = card_mask(front, radius)

    # The back card: the same card, moved down-left and turned, peeking out at the bottom left.
    back_box = (front[0] - 22, front[1] + 34, front[2] - 22, front[3] + 34)

    def turned(mask):
        return mask.rotate(-16, resample=Image.BICUBIC, center=(u(140), u(140)))

    # The gap between the cards: the front card grown by a margin, cut out of the back card.
    back = ImageChops.subtract(turned(card_mask(back_box, radius)),
                               card_mask(grow(front, gap_margin), radius + gap_margin))

    # Each card's outline: the card less the same card shrunk by the outline's width (for the
    # back card, less the gap grown by it too), worked out from the shapes, so it is exact.
    front_inner = card_mask(grow(front, -outline), max(radius - outline, 0))
    back_inner = ImageChops.subtract(
        turned(card_mask(grow(back_box, -outline), max(radius - outline, 0))),
        card_mask(grow(front, gap_margin + outline), radius + gap_margin + outline))

    art = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    if not single:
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

    if not single:
        art.alpha_composite(fill(ImageChops.subtract(back, back_inner), OUTLINE))
    art.alpha_composite(fill(ImageChops.subtract(front_mask, front_inner), OUTLINE))
    if single:
        art = art.crop(tuple(u(v) for v in SINGLE_CROP))
    return art.resize((size, size), Image.LANCZOS)


def main() -> None:
    icon = draw()
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    # Each size drawn for itself (from the 4x drawing), not shrunk from the 256 px one.
    frames = [draw(s) for s in sizes]
    frames[-1].save(ROOT / "assets" / "app.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    icon.save(ROOT / "assets" / "app.png", optimize=True)
    print("wrote assets/app.ico and assets/app.png")


if __name__ == "__main__":
    main()
