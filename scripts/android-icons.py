# Regenerates the Android launcher icons from assets/brand:  uv run scripts/android-icons.py .
# The adaptive icon (Android 8+) is a dark layer plus the mark; launchers show only the middle
# 72 of its 108 dp, so the mark is drawn at 38% of the layer to sit well inside any mask.
# /// script
# dependencies = ["pillow"]
# ///
import sys
from PIL import Image, ImageDraw

root = sys.argv[1]
res = root + "/apps/android/src-tauri/gen/android/app/src/main/res"
INK = (13, 16, 25, 255)
S = 1024

src = Image.open(root + "/assets/brand/tutio-mark-dark-bg.png").convert("RGBA")
# Crop to the solid shape (the file carries a faint glow that would skew the size).
solid = src.getchannel("A").point(lambda v: 255 if v > 40 else 0)
mark = src.crop(solid.getbbox())
k = S * 0.38 / max(mark.size)
mark = mark.resize((round(mark.width * k), round(mark.height * k)), Image.LANCZOS)
fg = Image.new("RGBA", (S, S), (0, 0, 0, 0))
# A play triangle looks centred a little right of its box centre.
fg.paste(mark, ((S - mark.width) // 2 + int(S * 0.02), (S - mark.height) // 2), mark)
bg = Image.new("RGBA", (S, S), INK)

full = bg.copy()
full.alpha_composite(fg)
v = int(S * 72 / 108)
o = (S - v) // 2
visible = full.crop((o, o, o + v, o + v))


def masked(size, round_shape):
    im = visible.resize((size * 4, size * 4), Image.LANCZOS)
    m = Image.new("L", im.size, 0)
    box = (0, 0, im.width - 1, im.height - 1)
    if round_shape:
        ImageDraw.Draw(m).ellipse(box, fill=255)
    else:
        ImageDraw.Draw(m).rounded_rectangle(box, radius=im.width // 5, fill=255)
    out = Image.new("RGBA", im.size, (0, 0, 0, 0))
    out.paste(im, (0, 0), m)
    return out.resize((size, size), Image.LANCZOS)


for name, mul in (("mdpi", 1), ("hdpi", 1.5), ("xhdpi", 2), ("xxhdpi", 3), ("xxxhdpi", 4)):
    d = f"{res}/mipmap-{name}"
    layer = round(108 * mul)
    fg.resize((layer, layer), Image.LANCZOS).save(f"{d}/ic_launcher_foreground.png")
    bg.resize((layer, layer)).save(f"{d}/ic_launcher_background.png")
    legacy = round(48 * mul)
    masked(legacy, False).save(f"{d}/ic_launcher.png")
    masked(legacy, True).save(f"{d}/ic_launcher_round.png")
    print(name, layer, legacy)
