"""Count how complete each translated catalog is, for
tools/catalog-report.sh, which runs this program in `make check`.

usage: catalog-report.py <folder>

For each language folder under <folder>, the program prints one line: the
messages that the catalog shares with English, the ones that English
lacks, and the lines that a Fluent parser would refuse. The shell script
turns a fault of this program into a line of its own, so that the report
never fails the build.
"""

import os
import re
import sys

CATALOG = "sundog.ftl"
ENGLISH = "en"

# A language tag as the applet accepts a folder name: a language subtag,
# then an optional script, region and variants, joined by - or _.
TAG = re.compile(
    r"([a-z]{2,3}|[a-z]{5,8})([-_][a-z]{4})?([-_]([a-z]{2}|[0-9]{3}))?"
    r"([-_]([a-z0-9]{5,8}|[0-9][a-z0-9]{3}))*",
    re.IGNORECASE,
)
IDENTIFIER = re.compile(r"[a-zA-Z][a-zA-Z0-9_-]*")
NUMBER = re.compile(r"-?[0-9]+(\.[0-9]+)?")
FUNCTION = re.compile(r"[A-Z][A-Z0-9_-]*")
COMMENT = re.compile(r"#{1,3}( .*)?")


class Refused(Exception):
    """The entry being read is not valid Fluent."""


class Entry:
    """A reader of one entry of a catalog: a message or a term with the
    indented lines that continue it. It follows the Fluent syntax closely
    enough that a line it refuses is one that the applet's Fluent parser
    would drop too."""

    def __init__(self, text):
        self.text = text
        self.at = 0

    def peek(self, count=1):
        return self.text[self.at : self.at + count]

    def expect(self, literal):
        if not self.text.startswith(literal, self.at):
            raise Refused()
        self.at += len(literal)

    def match(self, pattern):
        found = pattern.match(self.text, self.at)
        if not found:
            raise Refused()
        self.at = found.end()
        return found.group(0)

    def blank_inline(self):
        while self.peek() == " ":
            self.at += 1

    def blank(self):
        while self.peek() in (" ", "\n"):
            self.at += 1

    def next_line_continues(self, stops):
        """Whether the line after the newline at the cursor goes on with the
        pattern: it is indented, and does not start an attribute, a variant
        or the end of a select expression. Blank lines between do not end
        it."""
        rest = self.text[self.at + 1 :]
        for line in rest.split("\n"):
            if line.strip() == "":
                continue
            return line.startswith(" ") and line.lstrip()[0] not in stops
        return False

    def pattern(self, stops):
        """Reads text and placeables up to the end of the pattern and says
        whether any of it was more than spaces."""
        filled = False
        while self.at < len(self.text):
            char = self.peek()
            if char == "{":
                self.at += 1
                self.placeable()
                filled = True
            elif char == "}":
                raise Refused()
            elif char == "\n":
                if not self.next_line_continues(stops):
                    break
                self.at += 1
            else:
                filled = filled or char != " "
                self.at += 1
        return filled

    def placeable(self):
        self.blank()
        if self.peek() == "{":
            self.at += 1
            self.placeable()
        else:
            self.inline()
            self.blank()
            if self.peek(2) == "->":
                self.at += 2
                self.variants()
        self.blank()
        self.expect("}")

    def inline(self):
        char = self.peek()
        if char == '"':
            self.string()
        elif char == "$":
            self.at += 1
            self.match(IDENTIFIER)
        elif char == "-" and IDENTIFIER.match(self.text, self.at + 1):
            self.at += 1
            self.match(IDENTIFIER)
            self.attribute_name()
            self.blank()
            if self.peek() == "(":
                self.arguments()
        elif NUMBER.match(self.text, self.at):
            self.match(NUMBER)
        elif char == "{":
            self.at += 1
            self.placeable()
        else:
            name = self.match(IDENTIFIER)
            if FUNCTION.fullmatch(name) and self.peek() == "(":
                self.arguments()
            else:
                self.attribute_name()

    def attribute_name(self):
        if self.peek() == ".":
            self.at += 1
            self.match(IDENTIFIER)

    def string(self):
        self.expect('"')
        while True:
            char = self.peek()
            if char in ("", "\n"):
                raise Refused()
            self.at += 1
            if char == '"':
                return
            if char == "\\":
                escape = self.peek()
                self.at += 1
                if escape == "u":
                    self.match(re.compile(r"[0-9a-fA-F]{4}"))
                elif escape == "U":
                    self.match(re.compile(r"[0-9a-fA-F]{6}"))
                elif escape not in ('"', "\\"):
                    raise Refused()

    def arguments(self):
        self.expect("(")
        self.blank()
        while self.peek() != ")":
            start = self.at
            name = IDENTIFIER.match(self.text, self.at)
            if name:
                self.at = name.end()
                self.blank()
                if self.peek() == ":":
                    self.at += 1
                    self.blank()
                    if self.peek() == '"':
                        self.string()
                    else:
                        self.match(NUMBER)
                else:
                    self.at = start
                    self.inline()
            else:
                self.inline()
            self.blank()
            if self.peek() == ",":
                self.at += 1
                self.blank()
            elif self.peek() != ")":
                raise Refused()
        self.at += 1

    def variants(self):
        defaults = 0
        count = 0
        while True:
            self.blank()
            if self.peek() == "*":
                self.at += 1
                defaults += 1
            elif self.peek() != "[":
                break
            self.expect("[")
            self.blank()
            if NUMBER.match(self.text, self.at):
                self.match(NUMBER)
            else:
                self.match(IDENTIFIER)
            self.blank()
            self.expect("]")
            self.blank_inline()
            if not self.pattern("[*}"):
                raise Refused()
            count += 1
        if count == 0 or defaults != 1:
            raise Refused()

    def read(self):
        """The ID of a message, None for a term, and the text after the
        entry's end, which is no part of any entry. Raises Refused when the
        entry is not valid Fluent."""
        term = self.peek() == "-"
        if term:
            self.at += 1
        name = self.match(IDENTIFIER)
        self.blank_inline()
        self.expect("=")
        self.blank_inline()
        filled = self.pattern(".[*}")
        attributes = 0
        while self.next_line_continues("[*}"):
            self.blank()
            self.expect(".")
            self.match(IDENTIFIER)
            self.blank_inline()
            self.expect("=")
            self.blank_inline()
            if not self.pattern(".[*}"):
                raise Refused()
            attributes += 1
        if term and not filled:
            raise Refused()
        if not filled and attributes == 0:
            raise Refused()
        return (None if term else name), self.text[self.at :]


def entries(text):
    """Splits a catalog into its entries, each a list of lines: a line that
    starts with a letter, a hyphen or a hash starts an entry, and any other
    line belongs to the entry before it. Fluent itself starts again at such
    a line after an error, and the closing brace of a select expression is
    often written in the first column. Blank lines around an entry are
    dropped, so that they are never counted as refused."""
    found = [[]]
    for line in text.replace("\r\n", "\n").split("\n"):
        if re.match(r"[a-zA-Z#-]", line):
            found.append([line])
        else:
            found[-1].append(line)
    for lines in found:
        while lines and not lines[-1].strip():
            lines.pop()
        while lines and not lines[0].strip():
            lines.pop(0)
    return [lines for lines in found if lines]


def read_catalog(text):
    """The message IDs of a catalog and the count of lines refused."""
    ids = set()
    refused = 0
    for lines in entries(text):
        first = lines[0]
        if first.startswith("#"):
            if COMMENT.fullmatch(first):
                refused += len(lines) - 1
            else:
                refused += len(lines)
            continue
        try:
            name, rest = Entry("\n".join(lines)).read()
        except Refused:
            refused += len(lines)
            continue
        refused += sum(1 for line in rest.split("\n") if line.strip())
        if name is not None:
            ids.add(name)
    return ids, refused


def main(folder):
    with open(os.path.join(folder, ENGLISH, CATALOG), encoding="utf-8") as file:
        english, _ = read_catalog(file.read())
    for tag in sorted(os.listdir(folder)):
        path = os.path.join(folder, tag, CATALOG)
        if tag == ENGLISH or not TAG.fullmatch(tag) or not os.path.isfile(path):
            continue
        with open(path, "rb") as file:
            raw = file.read()
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            print(f"catalog {tag}: not UTF-8")
            continue
        ids, refused = read_catalog(text)
        print(
            f"catalog {tag}: {len(ids & english)} of {len(english)} entries, "
            f"{len(ids - english)} unknown, {refused} lines that do not parse"
        )


main(sys.argv[1])
