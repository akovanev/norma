#!/usr/bin/env python3
"""Prints prompt block N of a Markdown file, or lists the blocks.

    python3 -I .claude/skills/model-test-run/block.py <file> [N]

A block is a fence of four backticks and `text` to the next line of four
backticks. N counts from 1, in the order of the file. With no N, a file of
exactly one block prints it. Otherwise, with no N or one out of range, the
blocks are listed (number, line, heading above, first words) and the exit
status is 1. A leading `@` on the file is dropped.
"""

import re
import sys


def blocks(text):
    found = []
    heading = ""
    inside = None
    for number, line in enumerate(text.split("\n"), 1):
        if inside is not None:
            if re.fullmatch(r"`{4}\s*", line):
                found.append(inside)
                inside = None
            else:
                inside["lines"].append(line)
        elif re.fullmatch(r"`{4}text\s*", line):
            inside = {"line": number, "heading": heading, "lines": []}
        elif re.match(r"#{1,6} ", line):
            heading = line.lstrip("#").strip()
    return found


def main():
    args = sys.argv[1:]
    if not args:
        print(__doc__)
        return 2
    path = args[0].lstrip("@")
    try:
        with open(path, encoding="utf-8") as f:
            found = blocks(f.read())
    except OSError as why:
        print(f"Cannot read {path}: {why}")
        return 2
    which = None
    if len(args) > 1:
        try:
            which = int(args[1])
        except ValueError:
            pass
    if which is None and len(args) == 1 and len(found) == 1:
        which = 1
    if which is not None and 1 <= which <= len(found):
        print("\n".join(found[which - 1]["lines"]))
        return 0
    if which is not None:
        print(f"{path} has no block {which}.")
    print(f"Blocks of {path}:")
    for i, one in enumerate(found, 1):
        first = next((l.strip() for l in one["lines"] if l.strip()), "")
        print(f"{i}. line {one['line']}, under \"{one['heading']}\": {first[:70]}")
    if not found:
        print("(none: a block opens with a line of four backticks and `text`)")
    return 1


if __name__ == "__main__":
    sys.exit(main())
