#!/usr/bin/env python3
"""A week of what the people in the README's and the App Store's pictures write.

    design/people/week.py FOLDER [PORT]

Starts a server of its own and has it all said there. FOLDER/robin is then the
account of whose screen the pictures show, at 9:41 in the morning; an app gets
it all once it's linked to that (`tether-cli approve CODE`). The server stays
on, with the right time again: its number is in FOLDER/server.pid.
"""

import os
import pathlib
import platform
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
TOP = HERE.parent.parent
BUILT = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", TOP / "target")) / "debug"
FOLDER = pathlib.Path(sys.argv[1]).resolve()
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 18095
URL = f"http://127.0.0.1:{PORT}"
ME, FRIENDS = "robin", ["mira", "jonas", "theo", "priya", "noor", "kit"]
MAC = platform.system() == "Darwin"
CLOCK = FOLDER / ("clock.dylib" if MAC else "clock.so")

server = None
shift = 0


def environment():
    return {**os.environ, "DYLD_INSERT_LIBRARIES" if MAC else "LD_PRELOAD": str(CLOCK), "SHIFT": str(shift)}


def at(day, clock):
    """From here on it's that many days from today, at that time."""
    global shift
    hours, minutes = map(int, clock.split(":"))
    shift = day * 86400 + (hours * 60 + minutes - (9 * 60 + 41)) * 60
    serve()


def serve():
    global server
    if server:
        server.terminate()
        server.wait()
    log = open(FOLDER / "server.log", "a")
    command = [BUILT / "tether-server", "--config", FOLDER / "tether.toml", "serve"]
    server = subprocess.Popen(command, env=environment(), stdout=log, stderr=log, start_new_session=True)
    for _ in range(100):
        try:
            urllib.request.urlopen(f"{URL}/v1/health", timeout=1)
            break
        except urllib.error.HTTPError:
            break
        except OSError:
            time.sleep(0.05)
    (FOLDER / "server.pid").write_text(str(server.pid))


def tether(who, *words):
    done = subprocess.run(
        [BUILT / "tether-cli", "--data", FOLDER / who, "--server", URL, *map(str, words)],
        env=environment(), capture_output=True, text=True,
    )
    if done.returncode:
        sys.exit(f"{who} {words}: {done.stderr or done.stdout}")
    return done.stdout


def says(who, where, *words):
    tether(who, "send", where, " ".join(words))


def message(who, where, words):
    """The start of a message's id, as `who` sees it."""
    lines = [line.split() for line in tether(who, "read", where).splitlines() if words in line]
    return lines[-1][1]


def reacts(who, where, words, emoji):
    tether(who, "react", where, message(who, where, words), emoji)


def answers(who, where, words, answer):
    tether(who, "reply", where, message(who, where, words), answer)


def group(name, owner, *people):
    tether(owner, "group", name, *people)
    for who in people:
        tether(who, "accept", name)


FOLDER.mkdir(parents=True, exist_ok=True)
libraries = ["-dynamiclib"] if MAC else ["-shared", "-fPIC"]
subprocess.run(["cc", *libraries, "-o", CLOCK, HERE / "clock.c"], check=True)
(FOLDER / "tether.toml").write_text(
    f'listen = "127.0.0.1:{PORT}"\ndata_dir = "{FOLDER}/server"\n[signup]\nper_ip_per_day = 100\n'
)

at(-7, "12:00")
for who in [ME, *FRIENDS]:
    tether(who, "register", who)
    tether(who, "picture", HERE / f"{who}.png")
for who in FRIENDS:
    tether(who, "dm", ME)
    says(who, ME, "hey, it's me")
    tether(ME, "accept", who)
    says(ME, who, "there you are!")
group("Cabin trip", "jonas", ME, "mira", "theo", "priya")
group("Friday games", "kit", ME, "priya", "noor")
group("Sunday run", "noor", ME, "jonas", "theo")

at(-4, "18:05")
says("theo", ME, "call me when you're home")
at(-3, "16:20")
says("kit", ME, "did the tickets come?")
says(ME, "kit", "sent it on, check your mail")
at(-3, "20:30")
says("jonas", ME, "you left your scarf here")
says(ME, "jonas", "keep it warm for me")
tether(ME, "read", "jonas")
at(-2, "18:30")
says(ME, "mira", "did you get home alright?")
at(-2, "18:41")
says("mira", ME, "yes, just soaked")
says("mira", ME, "next time I look at the weather first")
at(-1, "12:10")
says("noor", ME, "see you at six then")
at(-1, "17:45")
says("noor", "Sunday run", "seven at the bridge, as always")
at(-1, "19:12")
says("mira", ME, "are we still on for coffee tomorrow?")
at(-1, "19:15")
says(ME, "mira", "yes! ten at the usual place?")
at(-1, "19:16")
reacts("mira", ME, "usual place", "👍")
answers("mira", ME, "usual place", "perfect, see you there")
C = "Cabin trip"
at(-1, "20:02")
says("theo", C, "is everyone free this weekend?")
at(-1, "20:04")
says("mira", C, "yes. finally")
at(-1, "20:05")
says("priya", C, "me too, from friday noon")
says("jonas", C, "I'll look for something by the lake")
at(-1, "20:07")
says(ME, C, "with a fireplace please")
at(-1, "21:20")
says("priya", ME, "thanks for the lift!")
says(ME, "priya", "any time")

at(0, "8:12")
says("kit", "Friday games", "same server as last week?")
at(0, "8:51")
says("priya", C, "any luck with a place?")
at(0, "8:53")
tether("jonas", "send-file", C, HERE / "cabin.jpg")
says("jonas", C, "found it. sleeps six, has a dock")
at(0, "8:55")
says(ME, C, "the dock sells it")
for who in ["mira", "theo"]:
    reacts(who, C, "the dock sells it", "❤️")
at(0, "8:57")
says("theo", C, "who's bringing the big speaker")
at(0, "8:58")
says(ME, C, "me. and two sets of cards")
at(0, "9:28")
tether("mira", "send-file", ME, HERE / "coffee.jpg", "--caption", "got us the table by the window")
at(0, "9:30")
reacts(ME, "mira", "table by the window", "❤️")
says(ME, "mira", "on my way, ten minutes")
at(0, "9:32")
# How loud she talks: a few words, then a breath.
loud = ",".join(str(int(one) / 20) for one in "0478357640058367478500365874000487657376500378456840036573100")
tether("mira", "voice", ME, TOP / "ios/Tests/tone.ogg", "--ms", "14000", "--loudness", loud)
at(0, "9:33")
says(ME, "mira", "haha yes, that one")
at(0, "9:38")
says("jonas", ME, "can you bring the big pot?")
at(0, "9:40")
answers("priya", C, "two sets of cards", "cards yes, monopoly no")

at(0, "9:41")
for who in ["mira", "jonas", "theo", "priya"]:
    tether(who, "read", C)
tether("mira", "read", ME)
for where in [C, "Sunday run", "mira", "priya", "noor", "kit", "theo"]:
    tether(ME, "read", where)

# The first word of a message's line is when the server got it.
heard = int(tether(ME, "read", "theo").split("\n")[-2].split()[0])
if abs(heard + 4 * 86400 - 8 * 3600 - 24 * 60 - time.time()) > 300:
    sys.exit("the clock wasn't shifted")
shift = 0
serve()
print(f"all said; the server is {server.pid}")
