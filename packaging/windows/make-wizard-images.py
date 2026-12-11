"""Draws Setup's wizard images from Opal's app icon.

Run from anywhere with Python 3 and Pillow:

    python packaging/windows/make-wizard-images.py

It writes, next to this script:

  wizard-image-WxH.png       the panel beside the Welcome and Finish pages
  wizard-image-dark-WxH.png  the same, deeper, for Windows' dark mode
  wizard-small-N.png         the app icon, for the top of the other pages

The sizes are the ones Inno Setup 6.6 and later uses at each display
scaling (100% to 250%), so Setup can pick an exact fit rather than stretch.
The panel is drawn from the icon's own geometry and colours (see
packaging/icons/opal-presenter.svg): its blue-to-violet gradient, a soft
opal shimmer, and its three white beams. The output is the same every run.
"""

import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
ICON = HERE.parent / "icons" / "opal-presenter-512.png"

# The image areas Inno Setup 6.6+ uses at 100%, 125%, 150%, 175%, 200%,
# 225% and 250% scaling (from its WizardImageFile and WizardSmallImageFile
# help topics). The panel keeps an aspect ratio of 164:314.
PANEL_SIZES = [(202, 386), (269, 515), (336, 643), (403, 772), (430, 824), (498, 953), (534, 1022)]
SMALL_SIZES = [58, 77, 97, 116, 124, 143, 159]

# The icon's gradient, bottom-left to top-right.
GRADIENT = [(0.0, (0x0B, 0x6F, 0xD6)), (0.55, (0x3E, 0x4B, 0xE8)), (1.0, (0x7B, 0x3F, 0xEE))]
# Deeper stops for dark mode, so the panel doesn't glare beside a dark page.
GRADIENT_DARK = [(0.0, (0x08, 0x3A, 0x78)), (0.55, (0x22, 0x28, 0x86)), (1.0, (0x46, 0x22, 0x8C))]

# The icon's opal shimmer: (centre x, centre y, radius x, radius y, colour,
# opacity), in panel fractions.
SHIMMER = [
    (0.95, 0.10, 0.55, 0.22, (0xE5, 0x4F, 0xC8), 0.55),
    (0.05, 0.22, 0.50, 0.20, (0x19, 0xC6, 0xD9), 0.50),
    (0.95, 0.95, 0.55, 0.16, (0x2B, 0xD3, 0x9A), 0.30),
    (0.50, 0.62, 0.35, 0.12, (0xFF, 0xC8, 0x57), 0.18),
]

# The icon's three beams, in its 256-unit space: hub, far end of the
# first edge, the elliptical arc across the beam's end (rx, ry, rotation,
# end point), the far side of the hub, and the beam's colour.
BEAMS = [
    ((56.05, 199.55), (63.34, 39.08), (31, 13.02, 13), (123.75, 53.02), (59.95, 200.45), (0xFF, 0xFF, 0xFF)),
    ((56.59, 198.59), (147.8, 66.36), (31, 13.02, 45), (191.64, 110.2), (59.41, 201.41), (0xEA, 0xF6, 0xFF)),
    ((57.55, 198.05), (204.98, 134.25), (31, 13.02, 77), (218.92, 194.66), (58.45, 201.95), (0xFF, 0xEF, 0xFA)),
]
HUB = (58, 200, 13)

# Drawn this many times larger, then reduced, for smooth edges.
SUPERSAMPLE = 4


def arc_points(start, end, rx, ry, rotation, large, sweep, steps=64):
    """Points along an SVG elliptical arc (SVG 1.1, appendix F.6.5)."""
    phi = math.radians(rotation)
    cos_p, sin_p = math.cos(phi), math.sin(phi)
    dx, dy = (start[0] - end[0]) / 2, (start[1] - end[1]) / 2
    x1 = cos_p * dx + sin_p * dy
    y1 = -sin_p * dx + cos_p * dy
    scale = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry)
    if scale > 1:
        rx, ry = rx * math.sqrt(scale), ry * math.sqrt(scale)
    num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
    den = rx * rx * y1 * y1 + ry * ry * x1 * x1
    factor = math.sqrt(max(0.0, num / den))
    if large == sweep:
        factor = -factor
    cx1, cy1 = factor * rx * y1 / ry, -factor * ry * x1 / rx
    cx = cos_p * cx1 - sin_p * cy1 + (start[0] + end[0]) / 2
    cy = sin_p * cx1 + cos_p * cy1 + (start[1] + end[1]) / 2

    def angle(ux, uy, vx, vy):
        a = math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)
        return a

    theta = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
    delta = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
    if not sweep and delta > 0:
        delta -= 2 * math.pi
    elif sweep and delta < 0:
        delta += 2 * math.pi
    points = []
    for i in range(steps + 1):
        t = theta + delta * i / steps
        ex, ey = rx * math.cos(t), ry * math.sin(t)
        points.append((cos_p * ex - sin_p * ey + cx, sin_p * ex + cos_p * ey + cy))
    return points


def beam_polygon(beam):
    hub, tip, (rx, ry, rotation), arc_end, hub_end, _ = beam
    return [hub, *arc_points(tip, arc_end, rx, ry, rotation, 0, 1), hub_end]


def gradient(size, stops):
    """The icon's diagonal gradient, running from bottom-left to top-right."""
    w, h = size
    # A diagonal at 45 degrees in the panel's own pixels, as in the icon.
    span = w + h
    ramp = Image.new("RGB", (span, 1))
    for x in range(span):
        t = x / (span - 1)
        for (t0, c0), (t1, c1) in zip(stops, stops[1:]):
            if t0 <= t <= t1:
                f = (t - t0) / (t1 - t0)
                ramp.putpixel((x, 0), tuple(round(a + (b - a) * f) for a, b in zip(c0, c1)))
                break
    ramp = ramp.resize((span, span), Image.Resampling.BILINEAR)
    ramp = ramp.rotate(45, resample=Image.Resampling.BICUBIC, expand=True)
    # Crop the middle so bottom-left is the start and top-right the end.
    cx, cy = ramp.width // 2, ramp.height // 2
    return ramp.crop((cx - w // 2, cy - h // 2, cx - w // 2 + w, cy - h // 2 + h))


def shimmer(base, strength):
    w, h = base.size
    out = base
    for fx, fy, frx, fry, colour, opacity in SHIMMER:
        mask = Image.new("L", (w, h), 0)
        cx, cy, rx, ry = fx * w, fy * h, frx * w, fry * h
        ImageDraw.Draw(mask).ellipse((cx - rx, cy - ry, cx + rx, cy + ry), fill=round(255 * opacity * strength))
        mask = mask.filter(ImageFilter.GaussianBlur(w * 0.16))
        out = Image.composite(Image.new("RGB", (w, h), colour), out, mask)
    return out


def beams_layer(size, scale, origin, opacity):
    """The three beams and their hub, as an RGBA layer."""
    w, h = size
    layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)

    def at(p):
        return (origin[0] + p[0] * scale, origin[1] + p[1] * scale)

    for beam in BEAMS:
        draw.polygon([at(p) for p in beam_polygon(beam)], fill=(*beam[5], round(255 * opacity)))
    x, y, r = HUB
    cx, cy = at((x, y))
    draw.ellipse((cx - r * scale, cy - r * scale, cx + r * scale, cy + r * scale), fill=(255, 255, 255, round(255 * opacity)))
    return layer


def panel(size, dark):
    w, h = size
    big = (w * SUPERSAMPLE, h * SUPERSAMPLE)
    image = gradient(big, GRADIENT_DARK if dark else GRADIENT)
    image = shimmer(image, 0.6 if dark else 1.0)
    image = image.convert("RGBA")

    # The icon's beams, crisp and white, a little above the middle, with a
    # soft shadow so they lift off the gradient.
    mark = big[0] * 0.58
    scale = mark / 192
    origin = ((big[0] - mark) / 2 - 48 * scale, big[1] * 0.42 - mark / 2 - 32 * scale)
    beams = beams_layer(big, scale, origin, 1.0)
    shadow = Image.new("RGBA", big, (0x10, 0x08, 0x40, 0))
    shadow.putalpha(beams.getchannel("A").point(lambda a: a * (0.45 if dark else 0.35)))
    shadow = ImageChops.offset(shadow, 0, round(big[0] * 0.02)).filter(ImageFilter.GaussianBlur(big[0] * 0.03))
    image = Image.alpha_composite(image, shadow)
    image = Image.alpha_composite(image, beams)
    return image.convert("RGB").resize(size, Image.Resampling.LANCZOS)


def small(size):
    """The app icon, inset a little so it doesn't touch the window's edge."""
    icon = Image.open(ICON).convert("RGBA")
    inner = round(size * 0.86)
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    offset = (size - inner) // 2
    out.alpha_composite(icon.resize((inner, inner), Image.Resampling.LANCZOS), (offset, offset))
    return out


def main():
    for old in HERE.glob("wizard-*.png"):
        old.unlink()
    for w, h in PANEL_SIZES:
        panel((w, h), dark=False).save(HERE / f"wizard-image-{w}x{h}.png", optimize=True)
        panel((w, h), dark=True).save(HERE / f"wizard-image-dark-{w}x{h}.png", optimize=True)
    for n in SMALL_SIZES:
        small(n).save(HERE / f"wizard-small-{n}.png", optimize=True)


if __name__ == "__main__":
    main()
