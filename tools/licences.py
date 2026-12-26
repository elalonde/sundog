#!/usr/bin/env python3
"""Check the licences of the applet's dependencies and write THIRD-PARTY.md.

sundog is MIT licensed, and a dependency may have any licence that sets no
terms on the licence of sundog's own code. The tool takes the packages that
the binary is built from for x86_64 Linux, as cargo tree lists them with the
features that are on, and
checks each package's licence expression against two lists: the licences that
are allowed, and the GPL, LGPL and AGPL families, which are refused. An ID on
neither list fails too, so that a new licence is looked at by a person before
it ships.

The same walk writes THIRD-PARTY.md: every package with its version, licence
and source, and the text of its licence files, because the bundle is a binary
distribution of these packages and MIT, BSD and Apache-2.0 ask that their
notices go with it. It writes the same text a second time as
THIRD-PARTY-NOTICES, beside the first file, which is the name a release looks
for.

Both files end with a section on the weather and place data that the applet
shows: Open-Meteo's data is under CC BY 4.0, which asks for credit, a link to
the licence and a note of what was changed, so the section gives these and
then the licence's legal code, from tools/licence-texts/CC-BY-4.0.txt. The tool
reads that file from the tree, never from the network, and refuses a copy whose
size or SHA-256 is not the one published, so that a cut or edited licence text
never ships.

usage: licences.py [--write] [--metadata FILE --tree FILE] [--licence-files FILE]
                   [--legal-code FILE] [--output FILE]

With no option the tool checks: it exits 1 when a package does not pass, when
the legal code is not the published one, or when the committed THIRD-PARTY.md
or THIRD-PARTY-NOTICES is not, byte for byte, what it would write. With --write
it writes the file, and still exits 1 when a package or the legal code does not
pass. --metadata and --tree read the output of cargo metadata and of cargo tree
from files instead of running cargo, and the other options replace the default
paths; the tests use them.
"""

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

ALLOWED = {
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "MPL-2.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "CC0-1.0",
    "BSL-1.0",
    "0BSD",
    "Unlicense",
    "CDLA-Permissive-2.0",
    "OpenSSL",
}
# Every version and suffix of these families binds the licence of the code that
# links them, with or without an exception.
REFUSED_PREFIXES = ("GPL-", "LGPL-", "AGPL-")

# The names of the files in a package's root that hold its licence or its
# notices, compared without regard to case.
LICENCE_FILE_PREFIXES = ("license", "licence", "copying", "notice", "copyright")

TARGET = "x86_64-unknown-linux-gnu"
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
# A release carries the notices under this name, which release tooling looks
# for, while the bundle and the docs use THIRD-PARTY.md. The tool writes both
# with the same text and checks both, so that the two can never differ.
NOTICES_NAME = "THIRD-PARTY-NOTICES"

# The credit of the data, word for word, after the packages. Open-Meteo's
# licence page asks for the name, a link to the licence and a note of changes;
# the place search's location data comes from GeoNames under the same licence;
# the National Weather Service is named so that the reader knows where every
# forecast and alert comes from.
DATA_HEADING = "## Data"
DATA_TEXT = """\
The forecast of a place whose source is Open-Meteo is weather data by
Open-Meteo.com (https://open-meteo.com/), licensed under CC BY 4.0
(https://creativecommons.org/licenses/by/4.0/). Sundog converts the
units of the values and rounds them. The models and national weather
services that Open-Meteo draws on are listed at
https://open-meteo.com/en/licence.

The place search uses the Open-Meteo geocoding API, with location data
from GeoNames (https://www.geonames.org/), licensed under CC BY 4.0.

The forecast and the alerts of a place whose source is US NWS are data
from the U.S. National Weather Service (https://www.weather.gov/).

The text of the licence CC BY 4.0 follows.
"""
# The plain-text legal code that Creative Commons publishes at
# https://creativecommons.org/licenses/by/4.0/legalcode.txt, by its size and
# digest. A copy that was cut short, saved with CR line ends or changed in one
# byte differs in one of them.
LEGAL_CODE_SIZE = 18657
LEGAL_CODE_SHA256 = "9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411"

TOKEN = re.compile(r"\s*(\(|\)|/|[A-Za-z0-9.+:-]+)")


class ExpressionError(Exception):
    """A licence expression that cannot be read."""


def tokens(expression):
    found = []
    position = 0
    expression = expression.strip()
    while position < len(expression):
        match = TOKEN.match(expression, position)
        if not match:
            raise ExpressionError(f"unexpected text at {expression[position:]!r}")
        found.append(match.group(1))
        position = match.end()
    return found


def alternatives(expression):
    """Return the expression as a list of alternatives, each a list of terms.

    The expression is read with the usual SPDX precedence: WITH binds tightest,
    then AND, then OR; the older slash counts as OR. A term is an ID, or an ID
    with its exception, as "Apache-2.0 WITH LLVM-exception". The expression
    passes when one alternative is made of allowed terms only, so expanding it
    into alternatives answers that directly.
    """
    words = tokens(expression)
    position = 0

    def peek():
        return words[position] if position < len(words) else None

    def take():
        nonlocal position
        word = peek()
        if word is None:
            raise ExpressionError("the expression ends too early")
        position += 1
        return word

    def any_of():
        result = all_of()
        while peek() in ("OR", "/"):
            take()
            result = result + all_of()
        return result

    def all_of():
        result = term()
        while peek() == "AND":
            take()
            right = term()
            result = [left + other for left in result for other in right]
        return result

    def term():
        word = take()
        if word == "(":
            inner = any_of()
            if take() != ")":
                raise ExpressionError("a parenthesis is not closed")
            return inner
        if word in (")", "/", "AND", "OR", "WITH"):
            raise ExpressionError(f"{word!r} where a licence ID belongs")
        if peek() == "WITH":
            take()
            word = f"{word} WITH {take()}"
        return [[word]]

    result = any_of()
    if peek() is not None:
        raise ExpressionError(f"unexpected {peek()!r}")
    return result


def is_refused(term):
    return term.split(" WITH ")[0].startswith(REFUSED_PREFIXES)


def judge(expression):
    """Return (passes, refused terms, terms on neither list) for an expression."""
    options = alternatives(expression)
    passes = any(all(term in ALLOWED for term in option) for option in options)
    refused, unknown = [], []
    for option in options:
        for term in option:
            if term in ALLOWED:
                continue
            target = refused if is_refused(term) else unknown
            if term not in target:
                target.append(term)
    return passes, refused, unknown


def run_cargo(arguments):
    result = subprocess.run(["cargo", *arguments], cwd=ROOT, check=False,
                            capture_output=True, text=True)
    if result.returncode != 0:
        raise SystemExit(f"licences: cargo {arguments[0]} failed: {result.stderr.strip()}")
    return result.stdout


def read_metadata(path):
    if path is not None:
        return json.loads(pathlib.Path(path).read_text(encoding="utf-8"))
    return json.loads(run_cargo(["metadata", "--locked", "--format-version", "1",
                                 "--filter-platform", TARGET]))


def read_tree(path):
    """The lines of cargo tree for the binary: one package per line.

    cargo tree follows only the dependencies that the build really uses: the
    normal and build ones (a dev dependency builds the tests, never the
    binary), for this target, with the features that are on. cargo metadata
    also lists the optional dependencies of features that are off, which
    never reach the binary, so the walk takes its packages from cargo tree.
    """
    if path is not None:
        return pathlib.Path(path).read_text(encoding="utf-8").splitlines()
    return run_cargo(["tree", "--locked", "--edges", "normal,build", "--target", TARGET,
                      "--prefix", "none", "--format", "{p}"]).splitlines()


# A line of cargo tree: the name, the version, then words in parentheses: the
# source, which is missing for crates.io, and the marks "proc-macro" and "*",
# the latter for a package already listed above.
TREE_LINE = re.compile(r"^(?P<name>\S+) v(?P<version>\S+)(?P<rest>( \([^()]*\))*)$")
TREE_MARKS = ("*", "proc-macro")


def parse_tree_line(line):
    """Return (name, version, source) of a cargo tree line, or None for a blank one."""
    if not line.strip():
        return None
    match = TREE_LINE.match(line.strip())
    if not match:
        raise SystemExit(f"licences: cannot read the cargo tree line {line!r}")
    groups = [group for group in re.findall(r"\(([^()]*)\)", match.group("rest"))
              if group not in TREE_MARKS]
    if len(groups) > 1:
        raise SystemExit(f"licences: cannot read the cargo tree line {line!r}")
    source = groups[0] if groups else None
    return match.group("name"), match.group("version"), source


def same_source(tree_source, package):
    """True when the source of a cargo tree line is the source of a package.

    cargo tree writes no source for crates.io, the folder for a local package,
    and for a git package its URL with the commit cut short after "#"; cargo
    metadata writes the registry, nothing, or the URL with the full commit.
    """
    source = package.get("source")
    if tree_source is None:
        return source == CRATES_IO
    if source is None:
        return pathlib.Path(tree_source) == package_root(package)
    if source.startswith("git+"):
        url, _, commit = source[4:].partition("#")
        tree_url, _, tree_commit = tree_source.partition("#")
        return url == tree_url and bool(tree_commit) and commit.startswith(tree_commit)
    return False


def shipped_packages(metadata, tree_lines):
    """The packages that the binary is built from, without the binary itself.

    The list is that of cargo tree; cargo metadata gives each package's
    licence and folder, matched by name, version and source.
    """
    by_name = {}
    for package in metadata["packages"]:
        by_name.setdefault((package["name"], package["version"]), []).append(package)
    root = metadata["resolve"]["root"]
    chosen = {}
    for line in tree_lines:
        parsed = parse_tree_line(line)
        if parsed is None:
            continue
        name, version, source = parsed
        found = [package for package in by_name.get((name, version), [])
                 if same_source(source, package)]
        if len(found) != 1:
            raise SystemExit(f"licences: cargo tree lists {name} {version} ({source}), "
                             f"which matches {len(found)} packages of cargo metadata")
        if found[0]["id"] != root:
            chosen[found[0]["id"]] = found[0]
    return sorted(chosen.values(),
                  key=lambda p: (p["name"], p["version"], p.get("source") or ""))


def read_licence_files(path):
    """Read the rows that give a licence to a package with no licence field."""
    rows = {}
    if not path.exists():
        return rows
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if number == 1 or not line.strip():
            continue
        cells = line.split("\t")
        if len(cells) != 3:
            raise SystemExit(f"licences: {path.name}:{number}: a row has three cells, "
                             "package, licence and licence file, separated by tabs")
        rows[cells[0]] = (cells[1], cells[2])
    return rows


def package_root(package):
    return pathlib.Path(package["manifest_path"]).parent


def licence_files_in(folder):
    return sorted(path for path in folder.iterdir()
                  if path.is_file() and path.name.lower().startswith(LICENCE_FILE_PREFIXES))


def checkout_root(folder):
    """The top of the git checkout that holds a package's folder, or None.

    Cargo writes the file .cargo-ok at the top of each git checkout and of
    each submodule in it, so the nearest folder upward that holds one is the
    repository the package came from.
    """
    for candidate in (folder, *folder.parents):
        if (candidate / ".cargo-ok").is_file():
            return candidate
    return None


def is_vendored(folder):
    """True when a package's folder is a copy that cargo vendor made.

    cargo vendor writes .cargo-checksum.json into the folder of each crate it
    copies, as the folder source of cargo needs; a registry or git checkout
    has no such file.
    """
    return (folder / ".cargo-checksum.json").is_file()


def licence_texts(package, row_file):
    """Return the text of each licence file of a package, or None.

    Many crates of a git workspace keep their licence only at the top of the
    repository. A git package with no licence file of its own, and no row,
    takes the licence files of its checkout's top folder.

    cargo vendor copies only the package's own folder, so in the source
    archive the top of the repository is gone. For a vendored package whose
    licence file is outside its folder the result is None, and the caller
    takes the texts from the committed notices, which were written in a clone
    where the whole checkout was at hand.
    """
    root = package_root(package)
    paths = licence_files_in(root)
    if not paths and row_file is None and (package.get("source") or "").startswith("git+"):
        top = checkout_root(root)
        if top is not None:
            paths = licence_files_in(top)
        elif is_vendored(root):
            return None
    if row_file is not None:
        named = (root / row_file).resolve()
        if is_vendored(root) and root.resolve() not in named.parents:
            return None
        if named not in [path.resolve() for path in paths]:
            paths.append(named)
    texts = []
    for path in paths:
        text = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
        text = "\n".join(line.rstrip() for line in text.split("\n")).strip("\n")
        texts.append(text)
    return texts


# render writes these lines and committed_texts finds the texts by them, so
# both take them from here.
TEXTS_HEADING = "## Licence texts"
USED_BY = "Used by: "
NO_FILE = "These packages ship no licence file: "


def label_of(package):
    """The name and version of a package, which is how the notices list it."""
    return f"{package['name']} {package['version']}"


def committed_texts(path):
    """Read back a notices file that render wrote.

    Return ({package label: [licence text, ...]}, {labels with no licence
    file}), the label being the package's name and version. A missing file
    gives two empty results.
    """
    try:
        lines = path.read_text(encoding="utf-8").split("\n")
    except FileNotFoundError:
        return {}, set()
    texts, bare = {}, set()
    try:
        index = lines.index(TEXTS_HEADING)
    except ValueError:
        return texts, bare
    # The data section and its legal code follow the packages' texts and
    # belong to no package, so the reading stops there.
    try:
        last = lines.index(DATA_HEADING, index)
    except ValueError:
        last = len(lines)
    while index < last:
        line = lines[index]
        if line.startswith(NO_FILE) and line.endswith("."):
            bare.update(line[len(NO_FILE):-1].split(", "))
        elif (line.startswith(USED_BY) and line.endswith(".") and index + 2 < len(lines)
              and lines[index + 2].endswith("text")):
            marks = lines[index + 2][:-len("text")]
            try:
                end = lines.index(marks, index + 3)
            except ValueError:
                break
            text = "\n".join(lines[index + 3:end])
            for label in line[len(USED_BY):-1].split(", "):
                texts.setdefault(label, []).append(text)
            index = end
        index += 1
    return texts, bare


def describe_source(source):
    if source is None:
        return "local"
    if source == CRATES_IO:
        return "crates.io"
    if source.startswith("git+"):
        url, _, commit = source[4:].partition("#")
        return f"{url.split('?')[0]} at {commit}"
    return source


def fence(text):
    """A code fence longer than any run of backticks in the text."""
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    return "`" * max(3, longest + 1)


def read_legal_code(path):
    """Read the legal code of CC BY 4.0 as it will be written.

    Return (text, failures). The file is read as bytes, so that CR line ends
    are seen rather than turned into LF, and a size or digest that is not the
    published one is a failure. The text is still returned, so that the check
    also names the notices that a changed copy would put out of date.
    """
    try:
        data = path.read_bytes()
    except OSError as error:
        return "", [f"cannot read the legal code of CC BY 4.0: {error}"]
    failures = []
    digest = hashlib.sha256(data).hexdigest()
    if len(data) != LEGAL_CODE_SIZE or digest != LEGAL_CODE_SHA256:
        failures.append(f"{path.name} is {len(data)} bytes with SHA-256 {digest}, not the "
                        f"published legal code of CC BY 4.0 ({LEGAL_CODE_SIZE} bytes, "
                        f"SHA-256 {LEGAL_CODE_SHA256})")
    return data.decode("utf-8", errors="replace"), failures


def render(packages, texts_of, licence_of, legal_code):
    lines = [
        "# Third-party software",
        "",
        "cosmic-ext-applet-sundog is built from the packages below. This file is",
        "written by `tools/licences.py`; `make check` fails when it is out of date.",
        "",
        "| Package | Version | Licence | Source |",
        "| --- | --- | --- | --- |",
    ]
    for package in packages:
        lines.append(f"| {package['name']} | {package['version']} | "
                     f"{licence_of[package['id']]} | {describe_source(package.get('source'))} |")
    # A text that several packages share word for word is written once, under
    # the list of those packages, in the order of its first package.
    groups = {}
    for package in packages:
        for text in texts_of[package["id"]]:
            key = " ".join(text.split())
            group = groups.setdefault(key, {"text": text, "users": []})
            label = label_of(package)
            if label not in group["users"]:
                group["users"].append(label)
    lines += ["", TEXTS_HEADING]
    for group in groups.values():
        marks = fence(group["text"])
        lines += ["", USED_BY + ", ".join(group["users"]) + ".", "", marks + "text",
                  group["text"], marks]
    bare = [label_of(p) for p in packages if not texts_of[p["id"]]]
    if bare:
        lines += ["", "## Packages with no licence file", "",
                  NO_FILE + ", ".join(bare) + "."]
    # The legal code is the last thing in the file, unfenced and unchanged, so
    # that the file ends with the licence exactly as it was published.
    lines += ["", DATA_HEADING, "", DATA_TEXT]
    return "\n".join(lines) + "\n" + legal_code


def main(argv):
    parser = argparse.ArgumentParser(prog="licences.py")
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--metadata")
    parser.add_argument("--tree")
    parser.add_argument("--licence-files", default=str(ROOT / "tools" / "licence-files.tsv"))
    parser.add_argument("--legal-code",
                        default=str(ROOT / "tools" / "licence-texts" / "CC-BY-4.0.txt"))
    parser.add_argument("--output", default=str(ROOT / "THIRD-PARTY.md"))
    args = parser.parse_args(argv)
    if (args.metadata is None) != (args.tree is None):
        parser.error("--metadata and --tree go together")

    rows = read_licence_files(pathlib.Path(args.licence_files))
    packages = shipped_packages(read_metadata(args.metadata), read_tree(args.tree))
    failures = []
    texts_of = {}
    licence_of = {}
    # A row that no shipped package needs is refused, so the table never
    # keeps a licence for a package that left the build, which a reader
    # would take for one that is shipped.
    unneeded = set(rows) - {package["name"] for package in packages
                            if not package.get("license")}
    for name in sorted(unneeded):
        failures.append(f"tools/licence-files.tsv: the row {name} names no shipped "
                        "package without a licence field; remove it")

    def read_texts(package, label, row_file):
        """The licence texts of a package; none, and a failure, for a file that cannot be read."""
        try:
            return licence_texts(package, row_file)
        except OSError as error:
            failures.append(f"{label}: cannot read its licence file: {error}")
            return []

    for package in packages:
        label = label_of(package)
        expression = package.get("license")
        row_file = None
        if not expression:
            if package["name"] not in rows:
                failures.append(f"{label}: no licence field and no row in "
                                "tools/licence-files.tsv")
                texts_of[package["id"]] = read_texts(package, label, None)
                licence_of[package["id"]] = "unknown"
                continue
            expression, row_file = rows[package["name"]]
        licence_of[package["id"]] = expression
        try:
            passes, refused, unknown = judge(expression)
        except ExpressionError as error:
            failures.append(f"{label}: cannot read the licence {expression!r}: {error}")
            passes, refused, unknown = True, [], []
        if not passes:
            parts = []
            if refused:
                parts.append("refused: " + ", ".join(refused))
            if unknown:
                parts.append("on neither list: " + ", ".join(unknown))
            failures.append(f"{label}: {expression}: " + "; ".join(parts))
        texts_of[package["id"]] = read_texts(package, label, row_file)

    output = pathlib.Path(args.output)
    unread = [package for package in packages if texts_of[package["id"]] is None]
    if unread:
        committed, bare = committed_texts(output)
        for package in unread:
            label = label_of(package)
            if label in committed:
                texts_of[package["id"]] = list(committed[label])
            elif label in bare:
                texts_of[package["id"]] = []
            else:
                failures.append(f"{label}: its licence file is outside its vendored "
                                f"folder, and {output.name} has no text for it")
                texts_of[package["id"]] = []
    legal_code, legal_failures = read_legal_code(pathlib.Path(args.legal_code))
    failures += legal_failures
    rendered = render(packages, texts_of, licence_of, legal_code).encode("utf-8")
    # Bytes on both sides, so that a committed file with CR line ends, which
    # reading as text would hide, is out of date as well.
    for path in (output, output.with_name(NOTICES_NAME)):
        if args.write:
            path.write_bytes(rendered)
        elif not path.exists() or path.read_bytes() != rendered:
            failures.append(f"{path.name} is not the output of the tool; "
                            "run tools/licences.py --write")
    for failure in failures:
        print(f"licences: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"licences: {len(packages)} packages pass")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
