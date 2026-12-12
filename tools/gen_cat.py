#!/usr/bin/env python3
# Draws the Kairo Cats (Madhav, Chiku, Professor Whiskers and Mochi) as
# pixel-art animation strips for the GNOME Shell extension:
#   cat/<character>/<anim>@<scale>.png  one row of 64x64 frames, pre-scaled
#                                       with nearest-neighbour (St smooths
#                                       scaled backgrounds, blurring pixels)
#   cat/<character>/cat.json            frames, speed, looping, pupil size and
#                                       where the eyes are in each frame, so
#                                       the extension can draw pupils that
#                                       follow the pointer
#   cat/<character>/{purr,meow}.ogg     each character's own synthesized
#                                       voice
# and the hub's portraits, crates/kairo-ui/resources/cats/<character>.png.
#
# The style is chibi pixel art: a big round head facing you, a small body,
# glossy eyes, cel shading and a chunky outline around every part. One
# parametric cat is drawn in layers (tail, body, legs, head with face and
# headwear, neckwear, held props), each outlined, shaped and dressed per
# character, so they are four different cats rather than four coats on one.
#
# Usage: tools/gen_cat.py [--sheet DIR]   (--sheet also writes contact sheets)
import json, math, pathlib, sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "extensions/gnome-shell/kairo@kairo.dev/cat"
PORTRAITS = ROOT / "crates/kairo-ui/resources/cats"
S, SCALES = 64, (1, 2, 3)
G = 62  # the ground line


def rgb(h, a=255):
    return tuple(int(h[i:i + 2], 16) for i in (1, 3, 5)) + (a,)


# --- The four cats ---------------------------------------------------------

CATS = {
    "madhav": dict(
        fur=rgb("#221E2C"), shade=rgb("#141119"), light=rgb("#3B3550"), belly=rgb("#2B2638"),
        outline=rgb("#4A4262"), iris=rgb("#F7B520"), iris_dark=rgb("#C27508"), inner_ear=rgb("#6E4A66"),
        nose=rgb("#8A5A70"), head=16, body=11, ears=1.0, tail="long", tail_w=4, eye=(7, 8), pupil=(3, 4),
        lids="open", fluff=False),
    "chiku": dict(
        fur=rgb("#F2923A"), shade=rgb("#D36F1E"), light=rgb("#FFB46A"), belly=rgb("#FFF1E0"),
        stripe=rgb("#B5531B"), outline=rgb("#5C2A10"), iris=rgb("#F79A22"), iris_dark=rgb("#9A4E0E"),
        inner_ear=rgb("#F7A08E"), nose=rgb("#E9707A"), head=17, body=13, ears=1.15, tail="fluffy",
        tail_w=6, eye=(7, 8), pupil=(3, 4), lids="open", fluff=False),
    "professor": dict(
        fur=rgb("#FFFFFF"), shade=rgb("#D9DDE8"), light=rgb("#FFFFFF"), belly=rgb("#FFFFFF"),
        outline=rgb("#4A4A5E"), iris=rgb("#8FAAC6"), iris_dark=rgb("#5A7594"), inner_ear=rgb("#F6B3C3"),
        nose=rgb("#F0909F"), head=17, body=14, ears=0.75, tail="fluffy", tail_w=7, eye=(7, 7), pupil=(3, 3),
        lids="half", fluff=True),
    "mochi": dict(
        fur=rgb("#FFF1E6"), shade=rgb("#F3D2C2"), light=rgb("#FFFFFF"), belly=rgb("#FFFFFF"),
        patch=rgb("#F8BC90"), patch2=rgb("#F7A4B6"), outline=rgb("#70404A"), iris=rgb("#8C4848"),
        iris_dark=rgb("#4E2228"), inner_ear=rgb("#FFA6BE"), nose=rgb("#F2708F"), blush=rgb("#FF9EB8"),
        head=18, body=11, ears=0.85, tail="question", tail_w=6, eye=(8, 9), pupil=(4, 4), lids="open",
        fluff=False),
}

GOLD, GOLD_DARK, GOLD_LIGHT = rgb("#F2B61C"), rgb("#B97E0C"), rgb("#FFE07A")
WHITE, INK = rgb("#FFFFFF"), rgb("#1A1620")
PINK, RED, BLUE = rgb("#F58FAE"), rgb("#E23A3A"), rgb("#8FD3FF")


# --- Small drawing helpers ---------------------------------------------------

def layer():
    return Image.new("RGBA", (S, S))


def ell(d, cx, cy, rx, ry, col):
    d.ellipse([round(cx - rx), round(cy - ry), round(cx + rx), round(cy + ry)], fill=col)


def outlined(img, col):
    """A chunky 1px outline around everything in the layer."""
    a = img.getchannel("A").point(lambda v: 255 if v else 0)
    ring = ImageChops.subtract(a.filter(ImageFilter.MaxFilter(3)), a)
    out = Image.new("RGBA", (S, S), col)
    out.putalpha(ring)
    out.alpha_composite(img)
    return out


def clip(marks, shape):
    """Keeps only the marks that fall on the shape."""
    mask = ImageChops.multiply(marks.getchannel("A"), shape.getchannel("A").point(lambda v: 255 if v else 0))
    marks.putalpha(mask)
    return marks


def shaded_ellipse(img, c, cx, cy, rx, ry, base=None, shade=None, light=None):
    """Cel shading: shade below right, base, a highlight up left."""
    d = ImageDraw.Draw(img)
    ell(d, cx, cy, rx, ry, shade or c["shade"])
    ell(d, cx - 1, cy - 1.5, rx - 1.5, ry - 2, base or c["fur"])
    if light is not False:
        ell(d, cx - rx * 0.35, cy - ry * 0.45, rx * 0.35, ry * 0.25, light or c["light"])


def heart(d, cx, cy, col, size=1):
    if size == 1:
        for x, y in ((-1, 0), (1, 0), (-2, 0), (2, 0)):
            d.point((cx + x, cy + y), fill=col)
        d.line([cx - 2, cy + 1, cx + 2, cy + 1], fill=col)
        d.line([cx - 1, cy + 2, cx + 1, cy + 2], fill=col)
        d.point((cx, cy + 3), fill=col)
    else:
        ell(d, cx - 1.5, cy, 1.8, 1.8, col)
        ell(d, cx + 1.5, cy, 1.8, 1.8, col)
        d.polygon([(cx - 3.3, cy + 0.6), (cx + 3.3, cy + 0.6), (cx, cy + 4)], fill=col)


# --- Poses -----------------------------------------------------------------

def pose(c, **k):
    """Sitting and facing you; animations tweak from here.

    mode: sit, side (walking, running, stretching), lie (on its side or
    back), curl (asleep) or hang (held up by the scruff)."""
    p = dict(mode="sit", dx=0, dy=0, squash=0, hx=0, hy=0, tilt=0, ears="up", eyes=c["lids"],
             brows=None, mouth="w", blush=False, paws="down", phase=0.0, tail=0.0, tail_up=0,
             flip_head=False, sway=0, flutter=0, glasses_dy=0, book=None, mug=False, flute=False,
             toy=None, look=0, belly_up=False, lean=0, stretch=0, reach=0, legs_up=False)
    p.update(k)
    return p


def geometry(c, p):
    """Where the head and body go for this pose."""
    r = c["head"]
    m = p["mode"]
    if m == "sit":
        body = (32, G - 12 - p["dy"], c["body"], 12 - p["squash"])
        head = (32 + p["lean"], G - 28 - p["dy"] + p["squash"] * 2)
    elif m == "side":
        body = (28 - p["stretch"], G - 13 - p["dy"] + p["stretch"], 15 + p["stretch"], 9 - p["stretch"] // 2)
        head = (38 + p["reach"], G - 27 - p["dy"] + p["stretch"] * 3)
    elif m == "lie":
        body = (32, G - 8, 15, 7)
        head = (38, G - 15) if not p["flip_head"] else (24, G - 15)
    elif m == "curl":
        body = (31, G - 10 - p["dy"], 21, 10 + p["dy"])
        head = (39, G - 16)
    else:  # hang
        body = (32, 47, 9, 12)
        head = (32, 25)
    return body, (head[0] + p["hx"], head[1] + p["hy"], r)


# --- Parts -----------------------------------------------------------------

def tail(name, c, p, body):
    img = layer()
    d = ImageDraw.Draw(img)
    bx, by, brx, bry = body
    t, up = p["tail"], p["tail_up"]
    a = math.sin(t * 2 * math.pi)
    m = p["mode"]
    if m == "sit":
        base = (bx + brx - 3, G - 4)
        if c["tail"] == "question":
            pts = [base, (bx + brx + 5, G - 8), (bx + brx + 8, G - 18 - up), (bx + brx + 6 + a, G - 26 - up),
                   (bx + brx + 1 + a, G - 27 - up), (bx + brx - 1, G - 23 - up)]
        elif c["tail"] == "long":
            pts = [base, (bx + brx + 6, G - 6), (bx + brx + 10, G - 16 - up), (bx + brx + 9 + 2 * a, G - 27 - up),
                   (bx + brx + 5 + 3 * a, G - 32 - up)]
        else:
            pts = [base, (bx + brx + 6, G - 7), (bx + brx + 9 + a, G - 17 - up), (bx + brx + 7 + 2 * a, G - 25 - up)]
    elif m == "side":
        tx = bx - brx + 2
        pts = [(tx + 3, by), (tx - 2, by - 4), (tx - 4 + a, by - 11 - up), (tx - 2 + 2 * a, by - 16 - up)]
    elif m == "curl":
        pts = [(bx - brx + 3, by + 4), (bx - 8, G - 1), (bx + 6, G - 1), (bx + 16, G - 3)]
    elif m == "lie":
        tx = bx - brx + 2 if not p["flip_head"] else bx + brx - 2
        s = -1 if not p["flip_head"] else 1
        pts = [(tx, by), (tx + s * 5, by - 3 + round(a * 2)), (tx + s * 7, by - 8 + round(a * 2))]
    else:  # hang: dangling
        pts = [(bx + 3, by + bry - 2), (bx + 6, by + bry + 4), (bx + 4 + round(a), G)]
    w = c["tail_w"]
    d.line(pts, fill=c["shade"], width=w, joint="curve")
    d.line([(x - 1, y - 1) for x, y in pts], fill=c["fur"], width=max(w - 2, 2), joint="curve")
    if name == "chiku":  # stripes along the tail
        for i in range(1, len(pts)):
            x, y = pts[i]
            d.line([x - 2, y - 1, x + 2, y + 1], fill=c["stripe"], width=2)
    if name == "mochi":
        ell(d, pts[-1][0], pts[-1][1], 2, 2, c["patch"])
    return outlined(img, c["outline"])


def body_part(name, c, p, body):
    img = layer()
    d = ImageDraw.Draw(img)
    bx, by, brx, bry = body
    m = p["mode"]
    f = c["fur"]

    def leg(x, top, bottom, w=5):
        d.rounded_rectangle([x, top, x + w, bottom], radius=2, fill=c["shade"])
        d.rounded_rectangle([x, top, x + w - 1, bottom - 1], radius=2, fill=f)

    if m == "sit":
        # Haunches, then the body, then the chest.
        for s in (-1, 1):
            ell(d, bx + s * (brx - 3), G - 5, 6, 5, c["shade"])
            ell(d, bx + s * (brx - 3) - 1, G - 6, 5, 4, f)
        shaded_ellipse(img, c, bx, by, brx, bry, light=False)
        d = ImageDraw.Draw(img)
        ell(d, bx, by + 2, brx - 5, bry - 4, c["belly"])
    elif m == "side":
        ph = p["phase"] * 2 * math.pi
        top = by + bry - 4
        for i, x in enumerate((bx - brx + 4, bx - brx + 10, bx + brx - 12, bx + brx - 6)):
            swing = round(2.5 * math.sin(ph + (math.pi if i % 2 else 0)))
            leg(x + swing, top - (p["stretch"] if i < 2 else 0), G - (0 if not p["dy"] else min(p["dy"], 6)))
        shaded_ellipse(img, c, bx, by, brx, bry, light=False)
        d = ImageDraw.Draw(img)
        ell(d, bx + 3, by + 3, brx - 7, bry - 5, c["belly"])
    elif m == "lie":
        if p["legs_up"]:
            for i, x in enumerate((bx - 12, bx - 4, bx + 4)):
                leg(x, by - bry - 6 + (i % 2) * 2, by - 2, 4)
        shaded_ellipse(img, c, bx, by, brx, bry, light=False)
        d = ImageDraw.Draw(img)
        if p["belly_up"]:
            ell(d, bx, by - 1, brx - 6, bry - 3, c["belly"])
    elif m == "curl":
        shaded_ellipse(img, c, bx, by, brx, bry)
        d = ImageDraw.Draw(img)
    else:  # hang
        for x in (bx - 7, bx + 2):
            leg(x, by + bry - 6, by + bry + 5, 5)
        shaded_ellipse(img, c, bx, by, brx, bry, light=False)
        d = ImageDraw.Draw(img)
        ell(d, bx, by + 2, brx - 4, bry - 4, c["belly"])

    # Markings, kept on the body.
    marks = layer()
    md = ImageDraw.Draw(marks)
    if name == "chiku":
        for i in range(-brx + 3, brx - 2, 5):
            md.arc([bx + i - 3, by - bry, bx + i + 3, by + bry // 2], 210, 330, fill=c["stripe"], width=2)
    if name == "mochi":
        ell(md, bx - brx * 0.5, by - bry * 0.3, brx * 0.45, bry * 0.4, c["patch"])
        ell(md, bx + brx * 0.55, by + bry * 0.2, brx * 0.3, bry * 0.3, c["patch2"])
    if name == "madhav":
        md.arc([bx - brx + 2, by - bry + 2, bx + brx - 2, by + bry - 2], 200, 290, fill=c["light"], width=1)
    if name == "professor" and m in ("sit", "side", "hang"):  # the cardigan
        green, dark = rgb("#43704C"), rgb("#2E5236")
        ell(md, bx, by - 1, brx + 1, bry + 1, dark)
        ell(md, bx - 1, by - 2, brx, bry, green)
        if m != "side":
            md.polygon([(bx - 3, by - bry), (bx + 3, by - bry), (bx + 1, by + bry), (bx - 1, by + bry)], fill=c["belly"])
            for i in range(3):
                md.point((bx + 4, by - bry + 4 + i * 4), fill=rgb("#E8D28A"))
                md.point((bx + 5, by - bry + 4 + i * 4), fill=rgb("#E8D28A"))
        md.line([bx - brx + 2, by + bry - 3, bx + brx - 2, by + bry - 3], fill=dark, width=2)
    img.alpha_composite(clip(marks, img))
    return outlined(img, c["outline"])


def paws(name, c, p, body, head):
    """Front paws in front of the body: resting, raised, waving, kneading."""
    img = layer()
    d = ImageDraw.Draw(img)
    bx, by, brx, bry = body
    hx, hy, r = head
    kind = p["paws"]
    m = p["mode"]
    spots = []
    if m == "sit":
        if kind == "down":
            spots = [(bx - 5, G - 2), (bx + 5, G - 2)]
        elif kind == "up":       # both raised beside the face (cheering, begging)
            spots = [(hx - r + 1, hy + 4 - p["reach"]), (hx + r - 1, hy + 4 - p["reach"])]
        elif kind == "beg":      # held together under the chin
            spots = [(hx - 4, hy + r - 1 - p["reach"]), (hx + 4, hy + r - 1 - p["reach"])]
        elif kind == "wave":
            spots = [(bx - 5, G - 2), (hx + r + 1, hy - 2 - p["reach"])]
        elif kind.startswith("knead"):
            up = kind.endswith("1")
            spots = [(bx - 5, G - 2 - (3 if up else 0)), (bx + 5, G - 2 - (0 if up else 3))]
        elif kind == "hold":     # holding something in front (book, mug)
            spots = [(bx - 7, by + 1), (bx + 7, by + 1)]
        elif kind == "face":     # a paw at the face (glasses, grooming)
            spots = [(bx - 5, G - 2), (hx + 6, hy + 2)]
    elif m == "hang":
        spots = [(hx - r + 2, hy + r - 4), (hx + r - 2, hy + r - 4)]
    elif m == "lie" and p["belly_up"]:
        spots = [(bx + brx - 8, by - bry - 3), (bx + brx - 2, by - bry - 1)]
    for x, y in spots:
        ell(d, x, y, 4, 3, c["shade"])
        ell(d, x - 0.5, y - 0.5, 3.5, 2.5, c["fur"])
    img = outlined(img, c["outline"])
    d = ImageDraw.Draw(img)
    for x, y in spots:
        if name == "mochi" and kind in ("up", "beg", "wave") or p["belly_up"]:
            heart(d, round(x), round(y) - 1, PINK)  # toe beans
        else:
            d.point((round(x) - 1, round(y) + 1), fill=c["outline"])
            d.point((round(x) + 1, round(y) + 1), fill=c["outline"])
    return img


def head_part(name, c, p, head, pupils):
    """Ears, head, face and headwear on one layer, so they tilt together.
    Returns it and the open eyes' sockets."""
    img = layer()
    d = ImageDraw.Draw(img)
    hx, hy, r = head
    rx, ry = r + 2, r - 2
    e = c["ears"]
    # Ears.
    if p["ears"] == "back":
        ears = [[(hx - rx + 1, hy - 2), (hx - rx - 4, hy - ry + 2), (hx - 6, hy - ry + 2)],
                [(hx + 6, hy - ry + 2), (hx + rx + 4, hy - ry + 2), (hx + rx - 1, hy - 2)]]
    else:
        tall = round((9 if p["ears"] == "perk" else 8) * e)
        ears = [[(hx - rx + 2, hy - ry + 6), (hx - rx + 3, hy - ry - tall), (hx - 4, hy - ry + 1)],
                [(hx + 4, hy - ry + 1), (hx + rx - 3, hy - ry - tall), (hx + rx - 2, hy - ry + 6)]]
    for ear in ears:
        d.polygon(ear, fill=c["shade"])
    for ear in ears:
        (x0, y0), (x1, y1), (x2, y2) = ear
        d.polygon([(x0 + 2, y0), ((x0 + x2) / 2, y1 + 3), (x2 - 1, y2 + 1)], fill=c["inner_ear"])
        d.polygon([(x0, y0 - 1), (x1, y1), ((x0 + x1) / 2 + 2, (y0 + y1) / 2 + 1)], fill=c["fur"])
    if name == "mochi":  # rounded ear tips
        for (_, (x1, y1), _) in ears:
            ell(d, x1, y1 + 1, 1.5, 1.5, c["fur"])
    # Head, with fluffy cheeks for the Professor.
    if c["fluff"]:
        for ang in list(range(130, 231, 20)) + list(range(-50, 51, 20)):
            a = math.radians(ang)
            ell(d, hx + math.cos(a) * rx, hy + 3 + math.sin(a) * ry * 0.8, 3.5, 3.5, c["shade"])
    shaded_ellipse(img, c, hx, hy, rx, ry)
    d = ImageDraw.Draw(img)
    # Markings on the head.
    marks = layer()
    md = ImageDraw.Draw(marks)
    if name == "chiku":
        for dx in (-4, 0, 4):
            md.line([hx + dx, hy - ry + 1, hx + dx, hy - ry + 5], fill=c["stripe"], width=2)
        for s in (-1, 1):
            md.line([hx + s * rx, hy + 1, hx + s * (rx - 4), hy + 2], fill=c["stripe"], width=2)
            md.line([hx + s * rx, hy + 4, hx + s * (rx - 4), hy + 4], fill=c["stripe"], width=1)
        ell(md, hx, hy + 8, 6, 4, c["belly"])
    if name == "mochi":
        ell(md, hx - rx + 3, hy - ry + 3, 7, 6, c["patch"])
        ell(md, hx + rx - 2, hy - 1, 4, 4, c["patch2"])
    img.alpha_composite(clip(marks, img))
    img = outlined(img, c["outline"])
    d = ImageDraw.Draw(img)
    # Inner-ear and face details after the outline, so they stay crisp.
    sockets = face(d, name, c, p, hx, hy, rx, ry, pupils)
    headwear(img, name, c, p, hx, hy, rx, ry, ears)
    if p["tilt"]:
        img = img.rotate(p["tilt"], resample=Image.NEAREST, center=(hx, hy + ry))
        if sockets and not pupils:  # tilted eyes can't track: draw them looking ahead
            return head_part(name, c, {**p}, head, True)[0], None
        sockets = None
    return img, sockets


def face(d, name, c, p, hx, hy, rx, ry, pupils):
    ew, eh = c["eye"]
    look = p["look"]
    ey = hy + 1
    centres = [hx - 7 + look, hx + 7 + look]
    kind = p["eyes"]
    sockets = []
    ol = c["outline"]
    for i, cx in enumerate(centres):
        x0, y0 = cx - ew // 2, ey - eh // 2
        k = kind
        if kind == "wink":
            k = "open" if i == 0 else "closed"
        if k in ("open", "wide", "sparkle", "sad", "angry", "half"):
            grow = 1 if k == "wide" else 0
            box = [x0 - grow, y0 - grow, x0 + ew - 1 + grow, y0 + eh - 1 + grow]
            d.ellipse([box[0] - 1, box[1] - 1, box[2] + 1, box[3] + 1], fill=INK)
            d.ellipse(box, fill=c["iris"])
            d.line([box[0] + 1, box[1], box[2] - 1, box[1]], fill=c["iris_dark"])
            if k == "half":  # heavy lids
                d.rectangle([box[0] - 1, box[1] - 1, box[2] + 1, box[1] + eh // 2 - 1], fill=c["fur"])
                d.line([box[0] - 1, box[1] + eh // 2 - 1, box[2] + 1, box[1] + eh // 2 - 1], fill=ol, width=1)
                sock = [box[0] + 1, box[1] + eh // 2, ew - 2, eh // 2]
            elif k == "angry":  # lids slanting in
                if i == 0:
                    d.polygon([(box[0] - 1, box[1] - 1), (box[2] + 2, box[1] - 1), (box[2] + 2, box[1] + 3)], fill=c["fur"])
                    d.line([box[0], box[1], box[2] + 1, box[1] + 3], fill=ol, width=1)
                else:
                    d.polygon([(box[0] - 2, box[1] - 1), (box[2] + 1, box[1] - 1), (box[0] - 2, box[1] + 3)], fill=c["fur"])
                    d.line([box[0] - 1, box[1] + 3, box[2], box[1]], fill=ol, width=1)
                sock = [box[0] + 1, box[1] + 3, ew - 2, eh - 4]
            else:
                sock = [box[0] + 1, box[1] + 1, ew - 2 + 2 * grow, eh - 2 + 2 * grow]
            if pupils or k == "sad":
                pw, ph = c["pupil"]
                px, py = sock[0] + (sock[2] - pw) // 2, sock[1] + (sock[3] - ph) // 2
                d.rectangle([px, py, px + pw - 1, py + ph - 1], fill=INK)
                d.rectangle([px, py, px + 1, py + 1], fill=WHITE)
            if k == "sparkle":
                d.point((box[2] - 1, box[3] - 2), fill=WHITE)
                d.point((box[2] - 2, box[3] - 1), fill=WHITE)
            if k == "sad":  # welling tears
                d.line([box[0], box[3] + 1, box[0], box[3] + 4], fill=BLUE, width=2)
                sock = None
            sockets.append(None if pupils else sock)
        elif k == "happy":  # ^ ^
            d.line([cx - 3, ey + 2, cx, ey - 2, cx + 3, ey + 2], fill=ol, width=2, joint="curve")
            sockets.append(None)
        elif k == "closed":  # ‿ ‿
            d.line([cx - 3, ey, cx - 1, ey + 2, cx + 1, ey + 2, cx + 3, ey], fill=ol, width=2)
            sockets.append(None)
        elif k == "heart":
            heart(d, cx, ey - 2, rgb("#FF5C8A"), 2)
            sockets.append(None)
        elif k == "dizzy":
            d.arc([cx - 3, ey - 3, cx + 3, ey + 3], 0, 300, fill=ol, width=1)
            d.arc([cx - 1, ey - 1, cx + 1, ey + 1], 90, 360, fill=ol, width=1)
            sockets.append(None)
        else:
            sockets.append(None)
    # Brows.
    b = p["brows"]
    l, rr = centres
    if b == "angry":
        d.line([l - 4, ey - eh // 2 - 3, l + 3, ey - eh // 2], fill=ol, width=2)
        d.line([rr - 3, ey - eh // 2, rr + 4, ey - eh // 2 - 3], fill=ol, width=2)
    elif b == "worried":
        d.line([l - 4, ey - eh // 2, l + 3, ey - eh // 2 - 3], fill=ol, width=1)
        d.line([rr - 3, ey - eh // 2 - 3, rr + 4, ey - eh // 2], fill=ol, width=1)
    elif b == "raised":
        d.arc([rr - 4, ey - eh // 2 - 5, rr + 4, ey - eh // 2], 200, 340, fill=ol, width=1)
    # Nose and mouth.
    nx, ny = hx + look, hy + 6
    if name == "mochi":
        heart(d, nx, ny - 1, c["nose"])
    else:
        d.polygon([(nx - 2, ny), (nx + 2, ny), (nx, ny + 2)], fill=c["nose"])
    m, my = p["mouth"], ny + 3
    if m in ("w", "smile"):
        d.line([nx - 3, my - 1, nx - 2, my, nx - 1, my, nx, my - 1, nx + 1, my, nx + 2, my, nx + 3, my - 1], fill=ol)
        if m == "smile":
            d.rectangle([nx - 1, my, nx + 1, my + 1], fill=rgb("#E2566E"))
    elif m in ("open", "yawn", "hiss"):
        w, h = (3, 4) if m == "open" else (4, 5) if m == "yawn" else (4, 3)
        d.rounded_rectangle([nx - w, my - 1, nx + w, my + h], radius=2, fill=rgb("#5A1E2A"))
        d.rectangle([nx - w + 1, my + h - 2, nx + w - 1, my + h - 1], fill=rgb("#F07A92"))
        if m == "hiss":
            d.point((nx - w + 1, my), fill=WHITE)
            d.point((nx + w - 1, my), fill=WHITE)
    elif m == "o":
        d.ellipse([nx - 2, my - 1, nx + 2, my + 3], fill=rgb("#5A1E2A"))
    elif m == "frown":
        d.arc([nx - 3, my, nx + 3, my + 4], 200, 340, fill=ol)
    elif m == "pout":
        d.ellipse([nx - 2, my - 1, nx + 2, my + 2], fill=c["nose"])
    elif m == "tongue":
        d.line([nx - 3, my - 1, nx - 1, my, nx + 1, my, nx + 3, my - 1], fill=ol)
        d.rectangle([nx, my, nx + 2, my + 2], fill=rgb("#F07A92"))
    # Blush and whiskers.
    if p["blush"] or name == "mochi":
        col = c.get("blush", rgb("#FF9EB8"))
        ell(d, hx - rx + 5, hy + 5, 2.5, 1.2, col)
        ell(d, hx + rx - 5, hy + 5, 2.5, 1.2, col)
    wc = c["shade"] if name != "madhav" else c["light"]
    droop = 1 if name == "professor" else 0
    for s in (-1, 1):
        d.line([hx + s * (rx - 2), hy + 6, hx + s * (rx + 1), hy + 5 + droop], fill=wc)
        d.line([hx + s * (rx - 2), hy + 8, hx + s * (rx + 1), hy + 9 + droop], fill=wc)
    return sockets if any(sockets) else None


def headwear(img, name, c, p, hx, hy, rx, ry, ears):
    d = ImageDraw.Draw(img)
    if name == "madhav":
        # Tilak: a slim golden mark rising from a small U on the forehead.
        t = hy - ry + 2
        d.line([hx - 2, t, hx - 2, t + 3, hx - 1, t + 4, hx + 1, t + 4, hx + 2, t + 3, hx + 2, t], fill=GOLD)
        d.line([hx, t + 1, hx, t + 3], fill=rgb("#E8503A"))
        # The peacock feather, tucked behind the right ear, swaying.
        (_, (ex, ey), _) = ears[1]
        sw = p["sway"]
        stem = [(ex - 4, ey + 12), (ex + sw // 2, ey + 9), (ex + 2 + sw, ey + 5)]
        f = layer()
        fd = ImageDraw.Draw(f)
        tx, ty = stem[-1]
        ell(fd, tx, ty - 4, 5, 7, rgb("#1F7F45"))
        ell(fd, tx, ty - 4, 4, 6, rgb("#33B35A"))
        ell(fd, tx, ty - 4, 3, 4, rgb("#17B3B0"))
        ell(fd, tx, ty - 4, 2, 2.5, rgb("#2547B8"))
        ell(fd, tx, ty - 4, 1, 1.2, rgb("#101A48"))
        for i in range(-4, 5, 2):  # barbs
            fd.point((tx + i, ty + 3 + abs(i) // 2), fill=rgb("#33B35A"))
        fd.line(stem, fill=rgb("#D9C27A"), width=1)
        img.alpha_composite(outlined(f, rgb("#0E3320")))
    elif name == "professor":
        # Round spectacles; they slide down the nose when he dozes.
        gy = hy + 1 + p["glasses_dy"]
        frame = rgb("#1E1C24")
        for cx in (hx - 7 + p["look"], hx + 7 + p["look"]):
            d.ellipse([cx - 6, gy - 6, cx + 6, gy + 6], outline=frame, width=2)
            d.arc([cx - 4, gy - 4, cx + 4, gy + 4], 200, 245, fill=WHITE)
        d.line([hx - 1 + p["look"], gy - 2, hx + 1 + p["look"], gy - 2], fill=frame, width=2)
        d.line([hx - rx, gy - 2, hx - 13, gy - 1], fill=frame)
        d.line([hx + 13, gy - 1, hx + rx, gy - 2], fill=frame)
    elif name == "mochi":
        # A pink bow on her left ear (your right).
        (_, (ex, ey), _) = ears[1]
        b = layer()
        bd = ImageDraw.Draw(b)
        pink, dark = rgb("#FF8FBA"), rgb("#E25C96")
        bd.polygon([(ex - 7, ey + 1), (ex - 1, ey + 4), (ex - 7, ey + 8)], fill=pink)
        bd.polygon([(ex + 5, ey + 1), (ex - 1, ey + 4), (ex + 5, ey + 8)], fill=pink)
        bd.line([ex - 6, ey + 3, ex - 3, ey + 4], fill=dark)
        bd.line([ex + 4, ey + 3, ex + 1, ey + 4], fill=dark)
        ell(bd, ex - 1, ey + 4, 1.5, 1.5, dark)
        img.alpha_composite(outlined(b, c["outline"]))


def neckwear(name, c, p, head, body):
    img = layer()
    d = ImageDraw.Draw(img)
    hx, hy, r = head
    ny = hy + r - 3
    if p["mode"] in ("lie", "curl"):
        return img
    if name == "madhav":
        f = p["flutter"]
        ell(d, hx, ny, 11, 3, GOLD_DARK)
        ell(d, hx, ny - 0.5, 10, 2.2, GOLD)
        d.line([hx - 8, ny - 1, hx + 8, ny - 1], fill=GOLD_LIGHT)
        # The knot and its flowing ends.
        d.polygon([(hx + 4, ny), (hx + 8, ny + 3), (hx + 5, ny + 4)], fill=GOLD)
        d.polygon([(hx + 5, ny + 2), (hx + 9 + f, ny + 9), (hx + 6 + f, ny + 10), (hx + 3, ny + 3)], fill=GOLD)
        d.polygon([(hx + 3, ny + 2), (hx + 2 + f, ny + 10), (hx, ny + 9), (hx + 1, ny + 2)], fill=GOLD_DARK)
        # The flute pendant.
        d.line([hx - 3, ny + 3, hx - 1, ny + 7], fill=GOLD_LIGHT, width=1)
    elif name == "chiku":
        d.polygon([(hx - 10, ny - 2), (hx + 10, ny - 2), (hx, ny + 7)], fill=rgb("#B8261E"))
        d.polygon([(hx - 9, ny - 2), (hx + 9, ny - 2), (hx, ny + 5)], fill=rgb("#E23A2C"))
        d.line([hx - 6, ny, hx + 6, ny], fill=rgb("#F26A52"))
        ell(d, hx, ny + 3, 2.5, 2.5, GOLD)
        d.line([hx - 1, ny + 4, hx + 1, ny + 4], fill=GOLD_DARK)
    elif name == "professor":
        tie, dark = rgb("#C42840"), rgb("#8A1A2C")
        d.polygon([(hx - 5, ny - 2), (hx, ny), (hx - 5, ny + 3)], fill=tie)
        d.polygon([(hx + 5, ny - 2), (hx, ny), (hx + 5, ny + 3)], fill=tie)
        ell(d, hx, ny, 1.5, 1.5, dark)
    elif name == "mochi":
        for i in range(-8, 9, 3):
            ell(d, hx + i, ny, 2, 1.8, rgb("#FFA7C7"))
        heart(d, hx, ny + 2, GOLD, 2)
    if p["flute"] and name == "madhav":  # playing: the flute across the mouth
        d.line([hx - 2, hy + 9, hx + 16, hy + 5], fill=GOLD_DARK, width=3)
        d.line([hx - 2, hy + 8, hx + 16, hy + 4], fill=GOLD, width=1)
        for i in range(3):
            d.point((hx + 6 + i * 3, hy + 7 - i), fill=GOLD_DARK)
    return outlined(img, c["outline"]) if img.getbbox() else img


def props(name, c, p, head, body):
    img = layer()
    d = ImageDraw.Draw(img)
    hx, hy, r = head
    bx, by, brx, bry = body
    if p["book"]:
        ox, oy = bx - 9, by - 3
        d.rectangle([ox, oy, ox + 18, oy + 12], fill=rgb("#8A4B2C"))
        d.rectangle([ox + 1, oy + 1, ox + 17, oy + 11], fill=rgb("#F4ECD6"))
        d.line([ox + 9, oy, ox + 9, oy + 12], fill=rgb("#8A4B2C"))
        rows = (oy + 3, oy + 5, oy + 7) if p["book"] == "up" else (oy + 5, oy + 7, oy + 9)
        for y in rows:
            d.line([ox + 3, y, ox + 7, y], fill=rgb("#9A9AA8"))
            d.line([ox + 11, y, ox + 15, y], fill=rgb("#9A9AA8"))
        if p["book"] == "upside":
            d.line([ox + 11, oy + 2, ox + 15, oy + 2], fill=INK)
    if p["mug"]:
        mx, my = bx + 8, by - 2
        d.rectangle([mx, my, mx + 7, my + 8], fill=WHITE)
        d.rectangle([mx + 1, my + 1, mx + 6, my + 2], fill=rgb("#6A4A30"))
        d.arc([mx + 6, my + 2, mx + 10, my + 6], 270, 90, fill=WHITE, width=2)
    if p["toy"]:
        tx, ty = p["toy"]
        ell(d, tx, ty, 4, 3, rgb("#A3A9B6"))
        ell(d, tx + 3, ty - 2, 1.5, 1.5, rgb("#F5A8BC"))
        d.point((tx + 3, ty), fill=INK)
        d.line([tx - 4, ty, tx - 8, ty - 3], fill=PINK)
    return outlined(img, c["outline"]) if img.getbbox() else img


def draw(name, p, pupils=False):
    c = CATS[name]
    body, head = geometry(c, p)
    hx, hy, r = head
    order = [tail(name, c, p, body), body_part(name, c, p, body)]
    img = layer()
    for part in order:
        img.alpha_composite(part)
    if p["mode"] in ("sit", "hang", "lie"):
        img.alpha_composite(paws(name, c, p, body, head))
    img.alpha_composite(neckwear(name, c, p, head, body) if not p["flute"] else layer())
    h, sockets = head_part(name, c, p, head, pupils)
    img.alpha_composite(h)
    if p["flute"]:
        img.alpha_composite(neckwear(name, c, p, head, body))
    if p["paws"] in ("up", "beg", "wave", "face", "hold") and p["mode"] == "sit":
        img.alpha_composite(paws(name, c, p, body, head))  # in front of the face
    img.alpha_composite(props(name, c, p, head, body))
    if p["paws"] == "hold" and p["mode"] == "sit":
        img.alpha_composite(paws(name, c, p, body, head))
    return img, sockets


# --- Animations ------------------------------------------------------------
# name -> (fps, loop, [poses]). Shared names first; each character's own
# signature animations after.

def shared(n):
    c = CATS[n]
    P = lambda **k: pose(c, **k)
    a = {}
    a["idle"] = (3, True, [P(dy=i % 2, tail=i / 4, sway=(0, 1, 0, -1)[i], flutter=i % 2) for i in range(4)])
    a["blink"] = (8, False, [P(eyes="closed"), P()])
    a["walk"] = (10, True, [P(mode="side", phase=i / 6, dy=i % 2, tail=i / 6, sway=(-1, 0, 1, 1, 0, -1)[i],
                              flutter=i % 3) for i in range(6)])
    a["run"] = (16, True, [P(mode="side", phase=i / 4, dy=(0, 3, 0, 3)[i], stretch=1, ears="up", reach=-2,
                             tail=i / 4, tail_up=-6, flutter=3, mouth="open") for i in range(4)])
    a["sleep"] = (2, True, [P(mode="curl", eyes="closed", dy=i % 2, glasses_dy=3) for i in range(4)])
    a["stretch"] = (6, False, [P(mode="side", stretch=k, eyes="closed" if k == 3 else c["lids"],
                                 mouth="yawn" if k == 3 else "w", tail_up=k * 2) for k in (0, 1, 3, 3, 1, 0)])
    a["happy"] = (5, True, [P(eyes="happy", mouth="smile", paws="up", dy=(0, 2, 0, 2)[i], tail=i / 4, tail_up=3,
                              blush=True, sway=i % 2 * 2 - 1) for i in range(4)])
    a["surprised"] = (8, False, [P(eyes="wide", mouth="o", ears="perk", dy=3), P(eyes="wide", mouth="o", ears="perk", dy=2),
                                 P(eyes="wide", mouth="o", ears="perk")])
    a["pet"] = (4, True, [P(eyes="happy", mouth="smile", blush=True, tilt=(-4, 0, 4, 0)[i], tail=i / 4, tail_up=2)
                          for i in range(4)])
    a["drag"] = (6, True, [P(mode="hang", eyes="wide", mouth="o", ears="back", tail=i / 3, sway=i % 2) for i in range(3)])
    a["land"] = (10, False, [P(squash=4, eyes="closed"), P(squash=2), P()])
    a["jump"] = (10, False, [P(squash=3, ears="perk"), P(mode="side", dy=6, stretch=1, ears="perk", tail_up=-4),
                             P(mode="side", dy=7, stretch=1, ears="perk", tail_up=-6, mouth="open")])
    a["type"] = (6, True, [P(paws=f"knead{i % 2}", eyes="happy" if n == "mochi" else c["lids"], tail=i / 4) for i in range(4)])
    a["greet"] = (5, True, [P(paws="wave", reach=3 * (i % 2), mouth="open" if i % 2 else "smile",
                              eyes="happy" if i % 2 else c["lids"], tail=i / 4) for i in range(4)])
    return a


def madhav():
    c = CATS["madhav"]
    P = lambda **k: pose(c, **k)
    return {
        "annoyed": (3, False, [P(eyes="half", brows="raised", mouth="w"), P(eyes="happy", mouth="smile")]),
        "meditate": (2, True, [P(eyes="closed", mouth="smile", paws="beg", dy=i % 2, sway=i % 2, tail=i / 4) for i in range(4)]),
        "flute": (4, True, [P(eyes="happy", flute=True, mouth="o", tilt=(-3, 0, 3, 0)[i], sway=(0, 1, 0, -1)[i],
                              paws="beg", tail=i / 4) for i in range(4)]),
        "bow": (4, False, [P(), P(hy=3, eyes="closed", mouth="smile", paws="beg"), P(hy=5, eyes="closed", mouth="smile", paws="beg"),
                           P(hy=3, eyes="closed", mouth="smile", paws="beg"), P(mouth="smile")]),
        "tilt": (3, True, [P(tilt=(6, 8, 6, 8)[i], mouth="smile", ears="perk", brows="worried" if i % 2 else None) for i in range(4)]),
        "worried": (3, True, [P(brows="worried", mouth="frown", ears="back", look=(0, -1, 0, 1)[i]) for i in range(4)]),
        "wink": (4, False, [P(eyes="wink", mouth="tongue", brows="raised"), P(eyes="wink", mouth="tongue", brows="raised"), P(mouth="smile")]),
        "hop": (8, False, [P(squash=3, eyes="happy"), P(dy=4, eyes="happy", mouth="open", paws="up", sway=1, flutter=3),
                           P(squash=2, eyes="happy", mouth="smile"), P(eyes="happy", mouth="smile")]),
        "lookup": (3, False, [P(look=1), P(look=1, ears="perk", mouth="smile"), P(look=1, mouth="smile")]),
    }


def chiku():
    c = CATS["chiku"]
    P = lambda **k: pose(c, **k)
    return {
        "annoyed": (6, True, [P(ears="back", brows="angry", eyes="angry", mouth="hiss", squash=i % 2) for i in range(4)]),
        "stomp": (8, True, [P(ears="back", brows="angry", eyes="angry", mouth="frown", paws=f"knead{i % 2}", dy=i % 2) for i in range(4)]),
        "puff": (6, True, [P(ears="back", brows="angry", eyes="angry", mouth="hiss", tail_up=8, tail=i / 4, dy=1) for i in range(4)]),
        "bounce": (8, True, [P(eyes="wide" if i % 2 else "happy", mouth="open", ears="perk", dy=6 * (i % 2),
                               paws="up" if i % 2 else "down", tail=i / 4) for i in range(4)]),
        "pounce": (10, False, [P(squash=4, ears="perk", eyes="wide"),
                               P(mode="side", dy=7, stretch=2, reach=2, eyes="wide", mouth="open", ears="perk"),
                               P(mode="lie", eyes="dizzy", mouth="o"), P(eyes="wide", mouth="o", ears="perk")]),
        "dizzy": (6, True, [P(eyes="dizzy", mouth="o", tilt=(-6, 0, 6, 0)[i], ears="back") for i in range(4)]),
        "chase": (12, True, [P(mode="side", phase=i / 4, reach=-14, eyes="wide", mouth="open", ears="perk", tail=i / 4,
                               tail_up=-4) for i in range(4)]),
        "fall": (6, False, [P(mode="lie", eyes="dizzy", mouth="o", legs_up=True)] * 3),
        "toy": (8, True, [P(toy=(48, (52, 40, 34, 40)[i]), eyes="wide", mouth="open", ears="perk", look=1,
                            paws="up" if i == 0 else "down") for i in range(4)]),
        "confused": (3, True, [P(ears="perk", tilt=(0, 8, 8, 0)[i], mouth="o", brows="raised" if i % 2 else None) for i in range(4)]),
        "sweat": (6, True, [P(ears="back", brows="worried", eyes="wide", mouth="o", squash=i % 2) for i in range(4)]),
        "dramatic": (3, True, [P(eyes="sad", brows="worried", ears="back", mouth="frown", hy=2) for _ in range(4)]),
    }


def professor():
    c = CATS["professor"]
    P = lambda **k: pose(c, **k)
    return {
        "annoyed": (3, True, [P(eyes="half", brows="angry", mouth="frown", ears="back") for _ in range(2)]),
        "doze": (2, False, [P(), P(eyes="half"), P(eyes="closed", hy=2, glasses_dy=1), P(eyes="closed", hy=4, glasses_dy=3, mouth="w")]),
        "adjust": (5, False, [P(paws="face", glasses_dy=1), P(paws="face", eyes="open"), P(paws="face", eyes="open", brows="raised"),
                              P(eyes="open", brows="raised")]),
        "slide": (2, False, [P(glasses_dy=0), P(glasses_dy=1), P(glasses_dy=3, eyes="open", brows="raised"), P(glasses_dy=3)]),
        "pillow": (1, True, [P(mode="lie", flip_head=True, eyes="closed", glasses_dy=3, mouth="w" if i % 2 else "o") for i in range(2)]),
        "read": (2, True, [P(book="up", paws="hold", eyes="half", look=(0, 1)[i % 2]) for i in range(4)]),
        "upside": (2, False, [P(book="upside", paws="hold", eyes="half"), P(book="upside", paws="hold", eyes="open", brows="raised"),
                              P(book="up", paws="hold", eyes="half")]),
        "yawn": (3, False, [P(eyes="closed", mouth="yawn", hy=-1), P(eyes="closed", mouth="yawn", hy=-2, ears="back"),
                            P(eyes="closed", mouth="w")]),
        "glance": (3, False, [P(eyes="half", look=1, brows="raised", glasses_dy=2), P(eyes="half", look=1, brows="raised", glasses_dy=2),
                              P(eyes="closed", glasses_dy=1)]),
        "dream": (1, True, [P(mode="curl", eyes="closed", dy=i % 2, mouth="smile", glasses_dy=3) for i in range(2)]),
        "fan": (6, True, [P(eyes="half", mouth="frown", tail_up=10 + 6 * (i % 2), tail=i / 4) for i in range(4)]),
        "sip": (2, False, [P(mug=True, paws="hold", eyes="half"), P(mug=True, paws="hold", eyes="closed", mouth="smile"),
                           P(mug=True, paws="hold", eyes="half")]),
        "disturbed": (6, False, [P(eyes="wide", mouth="o", glasses_dy=-1, ears="perk"), P(eyes="wide", mouth="open", glasses_dy=2),
                                 P(eyes="half", brows="angry", mouth="frown", glasses_dy=2)]),
    }


def mochi():
    c = CATS["mochi"]
    P = lambda **k: pose(c, **k)
    return {
        "annoyed": (3, True, [P(mouth="pout", brows="angry", eyes="closed", look=-2, ears="back", tilt=-6, lean=-3) for _ in range(2)]),
        "beg": (4, True, [P(eyes="sparkle", mouth="o", paws="beg", reach=2 * (i % 2), dy=1, ears="perk", tail=i / 4) for i in range(4)]),
        "sparkle": (3, True, [P(eyes="sparkle", mouth="smile", tilt=(0, 6, 6, 0)[i], ears="perk") for i in range(4)]),
        "flop": (6, False, [P(eyes="sad", mouth="frown"), P(mode="lie", eyes="sad", mouth="frown"),
                            P(mode="lie", eyes="open", mouth="o", look=1)]),
        "belly": (4, True, [P(mode="lie", belly_up=True, legs_up=True, eyes="happy", mouth="smile", tail=i / 4) for i in range(4)]),
        "rub": (5, True, [P(eyes="closed", mouth="smile", tilt=(8, 12, 8, 4)[i], lean=2, tail=i / 4, tail_up=2) for i in range(4)]),
        "purr": (8, True, [P(eyes="closed", mouth="smile", dy=i % 2, lean=(i % 2) - 0, blush=True) for i in range(4)]),
        "hop": (8, False, [P(squash=3, eyes="happy"), P(dy=5, paws="up", eyes="happy", mouth="open"), P(squash=2, eyes="happy"),
                           P(eyes="happy", mouth="smile")]),
        "wiggle": (8, True, [P(eyes="sparkle", mouth="smile", tail=i / 4, tail_up=4 * (i % 2), lean=(i % 2) * 2 - 1) for i in range(4)]),
        "pout": (2, True, [P(mouth="pout", brows="angry", look=-2, eyes="half" if i % 2 else "open", paws="beg") for i in range(2)]),
        "away": (2, True, [P(look=-3, mouth="pout", eyes="closed", tilt=-8) for _ in range(2)]),
        "curl": (2, True, [P(mode="curl", eyes="closed", dy=i % 2) for i in range(4)]),
        "love": (4, True, [P(eyes="heart", mouth="smile", dy=i % 2, paws="beg", tail=i / 4, tail_up=3) for i in range(4)]),
        "sad": (2, True, [P(eyes="sad", brows="worried", ears="back", mouth="frown") for _ in range(2)]),
    }


SIGNATURES = {"madhav": madhav, "chiku": chiku, "professor": professor, "mochi": mochi}


# --- Voices ----------------------------------------------------------------
# Original synthesized sounds in a soft game style: a "nya~" mew (pitch rises
# then falls, with a little vibrato) and a "prrrt" trill (a rolling, rising
# hum) for petting. Each character has its own pitch and pace.
VOICES = {
    #            base Hz, speed (1 = normal), brightness (0-1)
    "madhav": (640, 0.9, 0.35),
    "chiku": (920, 1.25, 0.55),
    "professor": (470, 0.8, 0.25),
    "mochi": (1120, 1.05, 0.45),
}


def sounds(name, out):
    import subprocess, struct, wave
    base, speed, bright = VOICES[name]
    rate = 44100

    def tone(f, t, phase):
        return phase + 2 * math.pi * f / rate

    def voice(phase):
        return math.sin(phase) + bright * 0.35 * math.sin(2 * phase) + bright * 0.12 * math.sin(3 * phase)

    def env(t, length, attack=0.03, release=0.18):
        return min(1, t / attack) * min(1, max(0, (length - t) / release))

    def save(dest, samples):
        raw = out / (dest + ".wav")
        peak = max(abs(v) for v in samples) or 1
        with wave.open(str(raw), "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate)
            w.writeframes(b"".join(struct.pack("<h", int(v / peak * 0.5 * 32767)) for v in samples))
        # A touch of room (two soft echoes) and no harsh highs.
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(raw), "-af",
                        "aecho=0.8:0.6:45|90:0.18|0.08,lowpass=f=5000,volume=-4dB",
                        "-c:a", "libvorbis", "-q:a", "6", str(out / (dest + ".ogg"))], check=True)
        raw.unlink()

    # Mew: "mi-" rising to "-yaa~" then falling, about a third of a second.
    length = 0.42 / speed
    phase, mew = 0.0, []
    for i in range(int(rate * length)):
        t = i / rate
        x = t / length
        contour = 1.0 + 0.32 * math.sin(math.pi * min(x * 1.6, 1)) - 0.18 * max(0, x - 0.6) / 0.4
        f = base * contour * (1 + 0.012 * math.sin(2 * math.pi * 6 * t))
        phase = tone(f, t, phase)
        mew.append(voice(phase) * env(t, length, 0.025, 0.2 / speed))
    save("meow", mew)

    # Purr trill: a rolling "prrr" that rises into a little chirp.
    length = 0.75 / speed
    phase, purr = 0.0, []
    for i in range(int(rate * length)):
        t = i / rate
        x = t / length
        f = base * 0.55 * (1 + 0.25 * x + 0.35 * max(0, x - 0.8) / 0.2)
        roll = 0.55 + 0.45 * math.sin(2 * math.pi * 26 * speed * t)
        phase = tone(f, t, phase)
        purr.append(voice(phase) * roll * env(t, length, 0.04, 0.15))
    if name == "mochi":  # only Mochi purrs on her own (characters.js)
        save("purr", purr)
    else:
        (out / "purr.ogg").unlink(missing_ok=True)

    # Pet boops: three tiny, soft "mew"s (pure tone, no edge), one per click.
    for n, lift in enumerate((1.0, 1.12, 0.92), 1):
        length = 0.16
        phase, boop = 0.0, []
        for i in range(int(rate * length)):
            t = i / rate
            x = t / length
            f = base * 1.15 * lift * (1 + 0.18 * math.sin(math.pi * x))
            phase = tone(f, t, phase)
            boop.append(math.sin(phase) * math.sin(math.pi * x) ** 1.5 * 0.55)
        save(f"pet{n}", boop)


# --- Output ----------------------------------------------------------------

def main():
    sheet_dir = pathlib.Path(sys.argv[sys.argv.index("--sheet") + 1]) if "--sheet" in sys.argv else None
    PORTRAITS.mkdir(parents=True, exist_ok=True)
    for name in CATS:
        out = OUT / name
        out.mkdir(parents=True, exist_ok=True)
        for old in out.glob("*@*.png"):
            old.unlink()
        anims = {**shared(name), **SIGNATURES[name]()}
        meta = {"frame": S, "scales": list(SCALES), "pupil": CATS[name]["pupil"], "anims": {}}
        rows = []
        for anim, (fps, loop, poses) in anims.items():
            frames = [draw(name, p) for p in poses]
            strip = Image.new("RGBA", (S * len(frames), S))
            for i, (img, _) in enumerate(frames):
                strip.paste(img, (i * S, 0))
            assert strip.size == (S * len(frames), S), (name, anim)
            for s in SCALES:
                strip.resize((strip.width * s, S * s), Image.NEAREST).save(out / f"{anim}@{s}.png", optimize=True)
            meta["anims"][anim] = {"frames": len(frames), "fps": fps, "loop": loop, "eyes": [e for _, e in frames]}
            # With pupils drawn in, for the contact sheet.
            rows.append((anim, [draw(name, p, pupils=True)[0] for p in poses]))
        sounds(name, out)
        (out / "cat.json").write_text(json.dumps(meta, separators=(",", ":")) + "\n")
        portrait = draw(name, pose(CATS[name], mouth="smile", eyes="open" if name != "professor" else "half"), pupils=True)[0]
        portrait.resize((S * 2, S * 2), Image.NEAREST).save(PORTRAITS / f"{name}.png", optimize=True)
        if sheet_dir:
            sheet_dir.mkdir(parents=True, exist_ok=True)
            cols = 8
            cells = [(a, f) for a, fs in rows for f in fs[:2]]
            sheet = Image.new("RGBA", (cols * S * 2, -(-len(cells) // cols) * S * 2), (236, 236, 240, 255))
            for i, (_, f) in enumerate(cells):
                sheet.alpha_composite(f.resize((S * 2, S * 2), Image.NEAREST), ((i % cols) * S * 2, (i // cols) * S * 2))
            sheet.save(sheet_dir / f"{name}.png")
        print(name, len(anims), "animations")


if __name__ == "__main__":
    main()
