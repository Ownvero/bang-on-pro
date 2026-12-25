#!/usr/bin/env python3
"""Puts the Bang On Pro name in the text people read.

    packaging/rebrand.py

Run it again after merging FilmCraft: it changes string literals in Rust sources and the
translations, never comments, identifiers, file formats or licence notices, and changes nothing the
second time. (Merging is easiest when it is run on FilmCraft's side first.)
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OLD, NEW = "FilmCraft", "Bang On Pro"
# one literal, or something that only looks like the start of one
TOKEN = re.compile(
    r"""//[^\n]*|/\*.*?\*/|b?r(?P<h>#*)".*?"(?P=h)|b?"(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'""",
    re.S,
)
# what a case ending looks like after the name, in the languages that add one
ENDING = re.compile(OLD + r"(?:['’][^\W\d_]+|[a-zčšžćđěüöäıа-яіїєґ]{1,4}\b)?")
# upstream's own names: the credit, the licence and the repository
SKIPPED = ("crates/dng/", "crates/matroska/")  # only names inside test files, which tests compare bit for bit
KEPT = ("Based on FilmCraft", "FilmCraft contributors")


def rust(text: str) -> str:
    def one(m: re.Match) -> str:
        t = m.group(0)
        if t.startswith("/") or any(k in t for k in KEPT):
            return t
        return re.sub(rf"\b{OLD}\b", NEW, t)

    return TOKEN.sub(one, text)


def translation(line: str) -> str:
    if line.startswith("#") or any(k in line for k in KEPT):
        return line
    return ENDING.sub(NEW, line)


def main() -> int:
    changed = 0
    for top in ("crates", "apps"):
        for path in (ROOT / top).rglob("*"):
            if str(path.relative_to(ROOT)).startswith(SKIPPED) or path.suffix not in (".rs", ".tsv") or not path.is_file():
                continue
            old = path.read_text(encoding="utf-8")
            new = rust(old) if path.suffix == ".rs" else "".join(translation(x) for x in old.splitlines(keepends=True))
            if new != old:
                path.write_text(new, encoding="utf-8")
                changed += 1
    print(f"{changed} files changed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
