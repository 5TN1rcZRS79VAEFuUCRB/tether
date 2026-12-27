# Fixed weights of Bricolage Grotesque for where the font can't be used with all its weights in one: iOS and Android
# each pick a face by its name, and on Windows Pango knows no such fonts. On Linux the desktop app uses the whole one
# (desktop/data/fonts), which this makes them from. Needs fonttools:
#     python cut.py ../../desktop/data/fonts/bricolage-grotesque.ttf ../../ios/Tether/Look/Fonts
import math
import sys

from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FROM, OUT = sys.argv[1], sys.argv[2]
# Name, its weight for others, where it is on the font's axes (weight and size: the title's is drawn for larger sizes),
# and whether it leans.
FACES = [
    ("Regular", 400, 400, 15, False),
    ("Italic", 400, 400, 15, True),
    ("Medium", 500, 540, 15, False),
    ("SemiBold", 600, 625, 15, False),
    ("Bold", 700, 690, 15, False),
    ("BoldItalic", 700, 690, 15, True),
    ("Title", 600, 640, 26, False),
]
# The font has no italics: letters that lean a little say the same.
LEAN = 9


def lean(font):
    slope = math.tan(math.radians(LEAN))
    glyphs = font.getGlyphSet()
    drawn = {}
    for name in font.getGlyphOrder():
        pen = TTGlyphPen(None)
        # Parts that are glyphs of their own are drawn out: those would lean twice.
        glyphs[name].draw(TransformPen(Outlines(glyphs, pen), (1, 0, slope, 1, 0, 0)))
        drawn[name] = pen.glyph()
    for name, glyph in drawn.items():
        font["glyf"][name] = glyph
        glyph.recalcBounds(font["glyf"])
        # Where a letter begins is said twice in a font.
        font["hmtx"][name] = (font["hmtx"][name][0], getattr(glyph, "xMin", 0))
    font["post"].italicAngle = -LEAN
    font["hhea"].caretSlopeRise, font["hhea"].caretSlopeRun = 1000, round(1000 * slope)


class Outlines(TransformPen):
    """Passes everything on, with parts drawn out."""

    def __init__(self, glyphs, pen):
        super().__init__(pen, (1, 0, 0, 1, 0, 0))
        self.glyphs = glyphs

    def addComponent(self, name, transform):
        self.glyphs[name].draw(TransformPen(self, transform))


for name, weight, wght, opsz, leans in FACES:
    font = instancer.instantiateVariableFont(TTFont(FROM), {"wght": wght, "opsz": opsz, "wdth": 100})
    if leans:
        lean(font)
    family = "Bricolage Grotesque" + (" Title" if name == "Title" else "")
    style = {"Title": "SemiBold", "BoldItalic": "Bold Italic"}.get(name, name)
    plain = style in ("Regular", "Italic", "Bold", "Bold Italic")
    names = font["name"]
    names.names = [record for record in names.names if record.nameID in (0, 5, 7, 8, 9, 10, 11, 12, 13, 14)]

    def put(number, text):
        names.setName(text, number, 3, 1, 0x409)
        names.setName(text, number, 1, 0, 0)

    put(1, family if plain else f"{family} {style}")
    put(2, style if plain else "Regular")
    put(3, f"1.001;ATLR;BricolageGrotesque-{name}")
    put(4, f"{family} {style}")
    put(6, f"BricolageGrotesque-{name}")
    if not plain:
        put(16, family)
        put(17, style)
    font["OS/2"].usWeightClass = weight
    bold = weight == 700
    kept = font["OS/2"].fsSelection & ~0b1100001
    font["OS/2"].fsSelection = kept | bold << 5 | leans | (not bold and not leans) << 6
    font["head"].macStyle = bold | leans << 1
    if "STAT" in font:
        del font["STAT"]
    path = f"{OUT}/BricolageGrotesque-{name}.ttf"
    font.save(path)
    print(path)
