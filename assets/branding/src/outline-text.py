"""Converts the few display lines used in brand graphics to paths, so the SVGs need no font.

Usage: python outline-text.py <hanken-grotesk-latin-wght-normal.woff2> <outlines.json>
Needs: pip install fonttools brotli uharfbuzz
"""

import io
import json
import re
import sys

import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

LINES = {
    "tagline1": (560, "Uptime, heartbeats and status pages"),
    "tagline2": (560, "on your own server"),
    "facts": (500, "Open source, written in Rust, by Domin Studio"),
}


def outline(source, weight, text):
    font = instantiateVariableFont(TTFont(source), {"wght": weight})
    font.flavor = None
    data = io.BytesIO()
    font.save(data)
    shaper = hb.Font(hb.Face(data.getvalue()))
    buffer = hb.Buffer()
    buffer.add_str(text)
    buffer.guess_segment_properties()
    hb.shape(shaper, buffer)
    glyphs, order, pen_x, path = font.getGlyphSet(), font.getGlyphOrder(), 0, ""
    for info, pos in zip(buffer.glyph_infos, buffer.glyph_positions):
        pen = SVGPathPen(glyphs, ntos=lambda v: str(round(v)))
        name = order[info.codepoint]
        glyphs[name].draw(TransformPen(pen, (1, 0, 0, -1, pen_x + pos.x_offset, 0)))
        path += pen.getCommands()
        pen_x += pos.x_advance
    return {"text": text, "width": pen_x, "d": re.sub(r"\s*([A-Z])\s*", r"\1", path)}


source, target = sys.argv[1:3]
with open(target, "w", encoding="utf-8", newline="\n") as f:
    json.dump({k: outline(source, w, t) for k, (w, t) in LINES.items()}, f, indent=1)
    f.write("\n")
