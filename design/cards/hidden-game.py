# What the others in a call see instead of a shared game that Windows hides from every program (see `is_hidden` in
# desktop/src/call/screen/win32.rs): it's sent as the share's picture. Needs Pillow and rsvg-convert, and Lucide's signs:
#     python hidden-game.py LUCIDE/icons ../../ios/Tether/Look/Fonts ../../desktop/data/hidden-game.webp
import io
import re
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

SIGNS, FONTS, OUT = sys.argv[1], sys.argv[2], sys.argv[3]
SIZE = (1280, 720)
# The look's own colours: ground, ink, dim and faint (desktop/src/look/colour.rs).
GROUND, INK, DIM, FAINT = "#16171c", "#f3eada", "#b7b2a9", "#96928a"
TITLE = "Windows hides this game"
# Large enough for a phone held upright, where all of it is as wide as the phone.
LINES = ["No app can show it while it's in full screen.", "Set it to borderless window in its video settings."]


def sign(name, size, colour):
    drawing = re.sub(r'width="24"\s+height="24"', f'width="{size}" height="{size}"', open(f"{SIGNS}/{name}.svg").read())
    drawing = drawing.replace("currentColor", colour).replace('stroke-width="2"', 'stroke-width="1.6"')
    return Image.open(io.BytesIO(subprocess.run(["rsvg-convert"], input=drawing.encode(), stdout=-1, check=True).stdout))


card = Image.new("RGB", SIZE, GROUND)
draw = ImageDraw.Draw(card)
middle = SIZE[0] // 2
mark = sign("monitor-off", 104, FAINT)
card.paste(mark, (middle - mark.width // 2, 168), mark)
draw.text((middle, 372), TITLE, INK, ImageFont.truetype(f"{FONTS}/BricolageGrotesque-Title.ttf", 68), "ms")
text = ImageFont.truetype(f"{FONTS}/BricolageGrotesque-Regular.ttf", 41)
for number, line in enumerate(LINES):
    draw.text((middle, 456 + 58 * number), line, DIM, text, "ms")
card.save(OUT, lossless=True, method=6)
