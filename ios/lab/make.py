#!/usr/bin/env python3
"""EXPERIMENT (branch list-try, never to be merged): cuts the chat's own scrolling out of Chat.swift for the test app."""
import re, sys, pathlib
here = pathlib.Path(__file__).resolve().parent
chat = (here.parent / "Tether/Chat.swift").read_text()

def cut(first, last):
    a = chat.index(first); b = chat.index(last, a)
    return chat[a:b]

pieces = cut("/// Where the chat is. Written at every step", "/// Back to the newest message: well up from it")
pieces += cut("private struct Wrapped: Layout", "/// Dragging a message to the left answers it.")

def swap(old, new, times=1):
    global pieces
    if pieces.count(old) != times: sys.exit(f"{old!r} is there {pieces.count(old)} times, not {times}")
    pieces = pieces.replace(old, new)

swap("withAnimation(animated ? .snappy(duration: 0.25) : nil) { scroll.scrollTo(Self.end, anchor: .bottom) }",
     "Try.toEnd(animated) { scroll.scrollTo(Self.end, anchor: .bottom) }")
swap("guard place.falseTop, !opening, !place.makingRoom else { return }",
     "guard Try.room, place.falseTop, !opening, !place.makingRoom else { return }")
swap("hair = hair == 0 ? 0.001 : 0\n", "hair = hair == 0 ? 0.001 : 0\n                Try.count(\"room\")\n")
swap("func came(_ me: UUID, _ row: String) { rows[me] = row }", "func came(_ me: UUID, _ row: String) { rows[me] = row; Try.count(\"came\") }")
swap("        left = row\n", "        left = row\n        Try.count(\"went\")\n")
pieces = re.sub(r"^private (final class|struct)", r"\1", pieces, flags=re.M)
pieces = pieces.replace("fileprivate var", "var")
(here / "pieces.swift").write_text("import SwiftUI\n\n" + pieces)
print(len(pieces.splitlines()), "lines")

# The app's own list, as it is, with a few things counted.
mine = (here / "own/MessageList.swift").read_text()
def put(old, new):
    global mine
    if mine.count(old) != 1: sys.exit(f"{old!r} is there {mine.count(old)} times")
    mine = mine.replace(old, new)
put("        guard layouts <= 30 else { return later() }\n", "        guard layouts <= 30 else { Try.count(\"over 30 layouts\"); return later() }\n        Try.count(\"layouts\")\n")
put("        list?.rowChanged(", "        Try.count(now - filled.at < 0.1 ? \"told after filling\" : \"told by themselves\")\n        list?.rowChanged(")
put("        filled = (CACurrentMediaTime(), eased)\n", "        filled = (CACurrentMediaTime(), eased)\n        Try.count(\"filled\")\n")
put("        let host = make(part)\n", "        let host = make(part)\n        Try.count(\"rows made\")\n")
(here / "MessageList.swift").write_text(mine)
(here / "Scrolling.swift").write_text((here / "own/Scrolling.swift").read_text())
