"""Engraves the guilloche ornaments used across laicai's pages.

Guilloche is the lathe-turned line work on banknotes and share certificates:
hard to forge, because every curve is the product of a few exact ratios.
That seemed the right ornament for software about trustworthy books.

    python3 assets/art/guilloche.py      # rewrites the SVGs beside this file

The coin is the old round one with the square hole, cut the same way.
The curves are hypotrochoids modulated by a slower wave (see
https://en.wikipedia.org/wiki/Guilloch%C3%A9 and
https://en.wikipedia.org/wiki/Hypotrochoid). Standard library only.
"""

import math
from pathlib import Path

HERE = Path(__file__).parent
COPPER, LIGHT, UMBER = "#B8693F", "#E3A57A", "#5A2E17"


def path(points):
    head, *rest = points
    return f"M{head[0]:.1f} {head[1]:.1f}" + "".join(f"L{x:.1f} {y:.1f}" for x, y in rest) + "Z"


def ring(cx, cy, radius, depth, lobes, wave, phase, steps=1080):
    """One closed lathe line: `lobes` ripples around a circle, the ripple
    depth itself swelling `wave` times per turn. Lines that differ only in
    phase cross each other and weave the mesh."""
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        swell = 0.55 + 0.45 * math.sin(wave * t)
        r = radius + depth * swell * math.sin(lobes * t + phase)
        pts.append((cx + r * math.cos(t), cy + r * math.sin(t)))
    return path(pts)


def band(width, height, lines, period, steps=900):
    """Interlaced sine ribbons for borders and rules."""
    out = []
    for k in range(lines):
        phase = 2 * math.pi * k / lines
        amp = height * 0.42
        pts = [
            (round(width * i / steps, 1), height / 2 + amp * math.sin(2 * math.pi * period * i / steps + phase)
             * math.cos(math.pi * period * i / steps / 3))
            for i in range(steps + 1)
        ]
        out.append("M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts))
    return out


def ribbon(width, height, lines, period, colours):
    """A strip that can be laid end to end: it closes on itself when `period` is a multiple of six."""
    assert period % 6 == 0
    return "".join(
        f'<path d="{d}" stroke="{colours[i % len(colours)]}" stroke-width="0.9" opacity="0.9"/>'
        for i, d in enumerate(band(width, height, lines, period, steps=480))
    )


def along(x0, y0, x1, y1, height, lines, period, inset=0.0):
    """The same ribbon between two points, for the border of the certificate."""
    length = math.hypot(x1 - x0, y1 - y0)
    c, n = (x1 - x0) / length, (y1 - y0) / length
    steps, out = int(length / 2), []
    for k in range(lines):
        phase, pts = 2 * math.pi * k / lines, []
        for i in range(steps + 1):
            u = length * i / steps
            v = height * 0.5 * math.sin(2 * math.pi * period * i / steps + phase) * math.cos(math.pi * period * i / steps / 3)
            pts.append((x0 + u * c - v * n, y0 + u * n + v * c))
        out.append("M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts))
    return out


def certificate(width, height, edge=21, corner=146):
    """The plate behind the name: a woven border all the way round, and a medallion in each corner for a figure."""
    body = []
    for x0, y0, x1, y1 in (
        (edge, edge, width - edge, edge), (edge, height - edge, width - edge, height - edge),
        (edge, edge, edge, height - edge), (width - edge, edge, width - edge, height - edge),
    ):
        period = 6 * max(1, round(math.hypot(x1 - x0, y1 - y0) / 190))
        for i, d in enumerate(along(x0, y0, x1, y1, 20, 5, period)):
            body.append(f'<path d="{d}" stroke="{(COPPER, LIGHT)[i % 2]}" stroke-width="0.8" opacity="0.85"/>')
    for inset in (edge - 14, edge + 14):
        body.append(f'<path d="M{inset} {inset}H{width - inset}V{height - inset}H{inset}Z" stroke="{COPPER}" stroke-width="0.9"/>')
    for cx in (corner, width - corner):
        for cy in (corner, height - corner):
            for radius, depth, lobes, wave, colour, count in ((90, 15, 36, 12, COPPER, 8), (69, 7, 24, 8, UMBER, 6)):
                for k in range(count):
                    d = ring(cx, cy, radius, depth, lobes, wave, 2 * math.pi * k / count, steps=540)
                    body.append(f'<path d="{d}" stroke="{colour}" stroke-width="0.6" opacity="0.75"/>')
    return "".join(body)


def squared(cx, cy, half, steps=720):
    """A square with its corners eased, as a die would cut it."""
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        c, n = math.cos(t), math.sin(t)
        # A superellipse of the eighth degree: square to the eye, with no corner to snag a lathe.
        r = half / (abs(c) ** 8 + abs(n) ** 8) ** 0.125
        pts.append((cx + r * c, cy + r * n))
    return path(pts)


def coin(size):
    """A cash coin turned on the lathe: round outside, square within, and
    eight swells to the turn, one for each side money can arrive from."""
    c = size / 2
    lines = []
    for radius, depth, lobes, colour, count in (
        (0.43 * size, 0.035 * size, 32, COPPER, 8),
        (0.33 * size, 0.055 * size, 16, LIGHT, 8),
        (0.24 * size, 0.035 * size, 8, UMBER, 8),
    ):
        for k in range(count):
            d = ring(c, c, radius, depth, lobes, 8, 2 * math.pi * k / count, steps=600)
            lines.append(f'<path d="{d}" stroke="{colour}" stroke-width="0.6" opacity="0.75"/>')
    for k in range(3):
        d = squared(c, c, (0.105 + 0.012 * k) * size)
        lines.append(f'<path d="{d}" stroke="{UMBER}" stroke-width="0.7" opacity="0.85"/>')
    return "".join(lines)


def cash():
    """The same coin at the size of a letter, to count with."""
    return (f'<circle cx="12" cy="12" r="10" fill="{LIGHT}" stroke="{UMBER}" stroke-width="1.2"/>'
            f'<circle cx="12" cy="12" r="7.6" stroke="{COPPER}" stroke-width="0.8"/>'
            f'<path d="M9 9H15V15H9Z" fill="#F6F3EC" stroke="{UMBER}" stroke-width="1.1"/>')


def svg(width, height, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
            f'width="{width}" height="{height}" fill="none" stroke-linecap="round">{body}</svg>\n')


def main():
    lines = []
    # Three concentric bands, each a dozen phase-shifted lines.
    for radius, depth, lobes, wave, colour in (
        (400, 70, 36, 6, COPPER),
        (255, 55, 24, 4, LIGHT),
        (130, 40, 12, 3, UMBER),
    ):
        for k in range(12):
            d = ring(500, 500, radius, depth, lobes, wave, 2 * math.pi * k / 12)
            lines.append(f'<path d="{d}" stroke="{colour}" stroke-width="0.6" opacity="0.7"/>')
    (HERE / "rosette.svg").write_text(svg(1000, 1000, "".join(lines)))

    (HERE / "coin.svg").write_text(svg(400, 400, coin(400)))

    (HERE / "certificate.svg").write_text(svg(1200, 700, certificate(1200, 700)))
    (HERE / "certificate-tall.svg").write_text(svg(600, 1560, certificate(600, 1560)))
    (HERE / "cash.svg").write_text(svg(24, 24, cash()))
    (HERE / "ribbon.svg").write_text(svg(240, 32, ribbon(240, 32, 6, 6, (COPPER, UMBER))))
    (HERE / "ribbon-stone.svg").write_text(svg(240, 32, ribbon(240, 32, 6, 6, ("#8D8A84", "#B9B4AA"))))

    rule = "".join(
        f'<path d="{d}" stroke="{(COPPER, LIGHT)[i % 2]}" stroke-width="0.8" opacity="0.8"/>'
        for i, d in enumerate(band(1200, 36, 6, 14))
    )
    (HERE / "rule.svg").write_text(svg(1200, 36, rule))


if __name__ == "__main__":
    main()
