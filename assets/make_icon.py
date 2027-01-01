"""Draws the logo at every size the app and the extension need.

A fennec, the desert fox of Algeria, on green glass, wearing a red crescent."""
import os
from PIL import Image, ImageChops, ImageDraw, ImageFilter
here = os.path.dirname(os.path.abspath(__file__)); S = 1024

def layer(): return Image.new("RGBA", (S, S))
def mask(draw):
    m = Image.new("L", (S, S)); draw(ImageDraw.Draw(m)); return m
def fill(m, top, bottom):
    g = Image.linear_gradient("L").resize((S, S))
    out = Image.composite(Image.new("RGBA", (S, S), bottom), Image.new("RGBA", (S, S), top), g)
    out.putalpha(m); return out

def curve(*segs):
    """Cubic Bezier outline: a start point, then (c1, c2, end) triples."""
    p, out = segs[0], []
    for a, b, c in segs[1:]:
        for i in range(40):
            t = i / 40; u = 1 - t
            out.append(tuple(u**3*p[k] + 3*u*u*t*a[k] + 3*u*t*t*b[k] + t**3*c[k] for k in (0, 1)))
        p = c
    return out
def both(pts):
    """The shape and its mirror image."""
    return mask(lambda d: (d.polygon(pts, fill=255), d.polygon([(S - x, y) for x, y in pts], fill=255)))
def union(*ms):
    out = ms[0]
    for m in ms[1:]: out = ImageChops.lighter(out, m)
    return out
def soft(m, r=5):
    return m.filter(ImageFilter.GaussianBlur(r)).point(lambda v: max(0, min(255, (v-108)*12)))

def draw(small):
    tile = mask(lambda d: d.rounded_rectangle((8, 8, S-9, S-9), 236, fill=255))
    im = layer(); im.alpha_composite(fill(tile, "#1fb572", "#004d34"))
    # Right-hand half of each part, mirrored.
    ear = soft(both(curve((528, 470), ((560, 330), (700, 150), (838, 92)), ((880, 76), (908, 108), (910, 150)), ((918, 300), (880, 450), (790, 590)), ((700, 620), (560, 580), (528, 470)))))
    inner = soft(both(curve((612, 452), ((650, 350), (740, 240), (826, 180)), ((848, 168), (856, 184), (856, 204)), ((856, 320), (820, 430), (748, 530)), ((700, 530), (640, 500), (612, 452)))))
    head = soft(both(curve((506, 398), ((620, 392), (730, 440), (786, 540)), ((812, 590), (836, 630), (866, 664)), ((800, 690), (770, 716), (716, 752)), ((650, 800), (590, 880), (506, 884)), ((506, 700), (506, 500), (506, 398)))))
    # White cheeks and muzzle; between them the fur narrows down to the nose.
    cheek = ImageChops.multiply(head, soft(both(curve((506, 742), ((560, 730), (590, 690), (640, 660)), ((710, 622), (790, 620), (900, 650)), ((900, 760), (760, 900), (506, 900)), ((506, 850), (506, 800), (506, 742))))))
    e = 1.3 if small else 1
    def eye(d, cx, w, h, dx=0, dy=0): d.ellipse((cx-w+dx, 612-h+dy, cx+w+dx, 612+h+dy), fill=255)
    eyes = mask(lambda d: [eye(d, c, 42*e, 50*e) for c in (384, 640)])
    glint = mask(lambda d: [eye(d, c, 14, 14, 14, -20) for c in (384, 640)])
    n = 1.35 if small else 1
    nose = soft(both(curve((506, 756), ((550, 752), (512+58*n, 758), (512+56*n, 782)), ((512+48*n, 756+62*n), (530, 756+80*n), (506, 756+82*n)), ((506, 810), (506, 780), (506, 756)))))
    # The crescent, hanging under the chin; at the smallest sizes it would read as a mouth.
    collar = layer().getchannel("A") if small else ImageChops.subtract(mask(lambda d: d.ellipse((182, 292, 842, 952), fill=255)), mask(lambda d: d.ellipse((212, 258, 812, 858), fill=255)))
    if not small:
        # Smaller and higher, so the crescent hangs clear of the chin.
        up = lambda m: m.transform((S, S), Image.AFFINE, (1/0.9, 0, 512 - 512/0.9, 0, 1/0.9, 80 - 72/0.9), Image.BICUBIC)
        ear, inner, head, cheek, eyes, glint, nose = map(up, (ear, inner, head, cheek, eyes, glint, nose))
    body = union(ear, head)
    dark = union(body, collar).filter(ImageFilter.GaussianBlur(22)).point(lambda v: v*0.42)
    sh = layer(); shadow = Image.new("RGBA", (S, S), "#00291c"); shadow.putalpha(dark); sh.paste(shadow, (0, 16))
    sh.putalpha(ImageChops.multiply(sh.getchannel("A"), tile)); im.alpha_composite(sh)
    im.alpha_composite(fill(collar, "#f0364a", "#c50f2a"))
    im.alpha_composite(fill(ear, "#f3c27c", "#d98f45"))
    im.alpha_composite(fill(inner, "#ffe9d6", "#eba98c"))
    if not small:
        # The head throws a little shade on the ears.
        g = fill(ImageChops.multiply(ear, head.filter(ImageFilter.GaussianBlur(20))), "#8a4a16", "#8a4a16"); g.putalpha(g.getchannel("A").point(lambda v: v*0.4)); im.alpha_composite(g)
    im.alpha_composite(fill(head, "#ffd596", "#e59a4c"))
    im.alpha_composite(fill(cheek, "#ffffff", "#fff3e2"))
    im.alpha_composite(fill(union(eyes, nose), "#3a2014", "#1d0f0a"))
    if not small:
        im.alpha_composite(fill(glint, "#ffffff", "#ffffff"))
        # Aero gloss and a bright rim.
        gloss = mask(lambda d: d.ellipse((-260, -620, S+260, 420), fill=255))
        g = fill(ImageChops.multiply(gloss, tile), "#ffffff", "#ffffff"); g.putalpha(g.getchannel("A").point(lambda v: v*0.13)); im.alpha_composite(g)
        rim = ImageChops.subtract(tile, tile.filter(ImageFilter.MinFilter(15))).filter(ImageFilter.GaussianBlur(3))
        g = fill(rim, "#ffffff", "#8fd0c0"); g.putalpha(ImageChops.multiply(rim, tile).point(lambda v: v*0.75)); im.alpha_composite(g)
    return im

big, tiny = draw(False), draw(True)
at = lambda n: (tiny if n <= 24 else big).resize((n, n), Image.LANCZOS)
for n in (16, 32, 48, 128, 256): at(n).save(f"{here}/icon{n}.png")
sizes = (16, 24, 32, 48, 64, 128, 256)
at(256).save(f"{here}/icon.ico", sizes=[(s, s) for s in sizes], append_images=[at(s) for s in sizes[:-1]])
open(f"{here}/icon64.rgba", "wb").write(at(64).tobytes())
