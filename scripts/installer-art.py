# Regenerates the NSIS installer bitmaps from assets/brand:  uv run scripts/installer-art.py .
# /// script
# dependencies = ["pillow"]
# ///
import sys
from PIL import Image, ImageDraw, ImageFilter
root = sys.argv[1]
out = root + "/apps/desktop/src-tauri/installer"
INK = (13, 16, 25)
mark = Image.open(root + "/assets/brand/tutio-mark-dark-bg.png").convert("RGBA")
print("mark", mark.size)
word = Image.open(root + "/assets/brand/tutio-wordmark.webp").convert("RGBA")
# The wordmark is drawn dark for light backgrounds: keep its shape, paint it white.
alpha = word.getchannel("A")
word = Image.new("RGBA", word.size, (245, 245, 245, 255))
word.putalpha(alpha)
print("word", word.size)

def glow_bg(w, h, cx, cy, r, color=(120, 90, 255)):
    bg = Image.new("RGB", (w, h), INK)
    g = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(g)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=color + (110,))
    g = g.filter(ImageFilter.GaussianBlur(r * 0.6))
    bg.paste(g, (0, 0), g)
    return bg

def fit(im, max_w, max_h):
    im = im.copy()
    im.thumbnail((max_w, max_h), Image.LANCZOS)
    return im

# Sidebar 164x314 (welcome + finish pages), drawn at 2x then downscaled for crisp edges.
S = 2
w, h = 164 * S, 314 * S
side = glow_bg(w, h, w // 2, int(h * 0.36), int(w * 0.55))
m = fit(mark, int(w * 0.56), int(w * 0.56))
side.paste(m, ((w - m.width) // 2, int(h * 0.36) - m.height // 2), m)
wm = fit(word, int(w * 0.62), int(h * 0.12))
side.paste(wm, ((w - wm.width) // 2, int(h * 0.62)), wm)
side = side.resize((164, 314), Image.LANCZOS)
side.save(out + "/sidebar.bmp")

# Header 150x57 (inner pages): dark strip with the mark on the right.
w, h = 150 * S, 57 * S
head = glow_bg(w, h, int(w * 0.8), h // 2, int(h * 0.9))
m = fit(mark, int(h * 0.78), int(h * 0.78))
head.paste(m, (w - m.width - 10 * S, (h - m.height) // 2), m)
head = head.resize((150, 57), Image.LANCZOS)
head.save(out + "/header.bmp")
print("ok")
