#!/usr/bin/env python3
"""Set the applet's version in every file that holds it.

The version is written in three places, which must agree: the package
version in Cargo.toml, the applet's own entry in Cargo.lock, and the file
VERSION, which release tooling reads without running cargo. A build with
--locked refuses a lock whose entry differs from Cargo.toml, so the three
change together or not at all. The User-Agent of every request is built from
the package version, so it follows without a change of its own.

A release also writes the AppStream metainfo file, which a software centre
reads to show the version and the day it came out. For a version with no
pre-release label the file gets one releases element with that version and
the UTC date of the run, in place of the one it had, so that a bump run
twice still leaves a single element. A version with a label, such as
0.2.0-dev, is no release, and the metainfo file stays as it is.

usage: version-bump.py <version> [--root DIR]

The version is three numbers, such as 0.1.0, and may end in a pre-release
label after a hyphen, such as 0.2.0-dev. --root names the tree to change; the
default is the tree this tool is in, and the tests use a copy.

Exit 0 when the files hold the version, also when they already did; 1 with
the reason when the version has another form or a file lacks the part to
change, and then no file is changed. A write that fails also exits 1, and
the message names the files that were written before it.
"""

import argparse
import datetime
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
METAINFO = pathlib.Path("data/io.github.elalonde.sundog.metainfo.xml")

VERSION_FORM = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?")
SECTION = re.compile(r"^\[.*\]\s*$")
VERSION_LINE = re.compile(r'^version = "[^"]*"$')
NAME_LINE = re.compile(r'^name = "([^"]*)"$')
COMPONENT_START = re.compile(r"^<component\b")
COMPONENT_END = "</component>"
RELEASES_START = "<releases>"
RELEASES_END = "</releases>"


class BumpError(Exception):
    """A file does not have the form the tool can change safely."""


def error_text(error):
    """The reason of an error, with the name of the file or program it is about.

    The text of a system error alone, such as "No such file or directory",
    does not say what is missing. The source archive tool prints its errors
    with this as well.
    """
    reason = getattr(error, "strerror", None)
    if reason and getattr(error, "filename", None):
        reason = f"{error.filename}: {reason}"
    return reason or str(error)


def package_section(lines):
    """Return the indexes of the lines of the [package] table of Cargo.toml."""
    try:
        start = lines.index("[package]")
    except ValueError:
        raise BumpError("Cargo.toml has no [package] table") from None
    end = start + 1
    while end < len(lines) and not SECTION.match(lines[end]):
        end += 1
    return range(start + 1, end)


def bump_manifest(text, version):
    """Return (package name, new text) of Cargo.toml."""
    lines = text.split("\n")
    section = package_section(lines)
    names = [NAME_LINE.match(lines[i]) for i in section]
    names = [match.group(1) for match in names if match]
    versions = [i for i in section if VERSION_LINE.match(lines[i])]
    if len(names) != 1 or len(versions) != 1:
        raise BumpError("the [package] table of Cargo.toml does not have exactly "
                        "one name line and one version line")
    lines[versions[0]] = f'version = "{version}"'
    return names[0], "\n".join(lines)


def bump_lock(text, name, version):
    """Return the new text of Cargo.lock, with the entry of the package itself changed.

    The package's own entry is the one with its name and no source line; a
    dependency of the same name would come from a registry or a git source.
    """
    blocks = text.split("\n[[package]]\n")
    found = []
    for index, block in enumerate(blocks):
        lines = block.split("\n")
        if f'name = "{name}"' in lines and not any(line.startswith("source = ")
                                                     for line in lines):
            found.append(index)
    if len(found) != 1:
        raise BumpError(f"Cargo.lock has {len(found)} entries of {name} without a "
                        "source, not one")
    lines = blocks[found[0]].split("\n")
    versions = [i for i, line in enumerate(lines) if VERSION_LINE.match(line)]
    if len(versions) != 1:
        raise BumpError(f"the entry of {name} in Cargo.lock has no single version line")
    lines[versions[0]] = f'version = "{version}"'
    blocks[found[0]] = "\n".join(lines)
    return "\n[[package]]\n".join(blocks)


def bump_metainfo(text, version, date):
    """Return the new text of the metainfo file, with one releases element.

    The file is read line by line rather than as XML, so that every other
    line keeps its bytes. A releases element that is there is taken out
    first, which is how a second bump replaces it instead of adding one.
    The new element goes right before the end of the component, indented as
    the first child of the component is.
    """
    lines = text.split("\n")
    opened = [i for i, line in enumerate(lines) if "<releases" in line]
    closed = [i for i, line in enumerate(lines) if RELEASES_END in line]
    if len(opened) > 1 or len(opened) != len(closed):
        raise BumpError("the metainfo file does not have at most one releases element "
                        "with an opening and a closing line")
    if opened:
        start, end = opened[0], closed[0]
        if (end <= start or lines[start].strip() != RELEASES_START
                or lines[end].strip() != RELEASES_END):
            raise BumpError("the releases element of the metainfo file does not have "
                            "its own opening and closing lines")
        del lines[start:end + 1]
    starts = [i for i, line in enumerate(lines) if COMPONENT_START.match(line)]
    ends = [i for i, line in enumerate(lines) if line.strip() == COMPONENT_END]
    if len(starts) != 1 or len(ends) != 1 or ends[0] <= starts[0] + 1:
        raise BumpError("the metainfo file does not have one component with its "
                        "children on lines of their own")
    child = lines[starts[0] + 1]
    indent = child[:len(child) - len(child.lstrip())]
    if not indent:
        raise BumpError("the first child of the component in the metainfo file is "
                        "not indented")
    lines[ends[0]:ends[0]] = [
        f"{indent}{RELEASES_START}",
        f'{indent * 2}<release version="{version}" date="{date}"/>',
        f"{indent}{RELEASES_END}",
    ]
    return "\n".join(lines)


def main(argv):
    parser = argparse.ArgumentParser(prog="version-bump.py")
    parser.add_argument("version")
    parser.add_argument("--root", default=str(ROOT))
    args = parser.parse_args(argv)
    if not VERSION_FORM.fullmatch(args.version):
        print(f"version-bump: {args.version!r} is not a version such as 0.1.0 "
              "(make version-bump VERSION=X.Y.Z)", file=sys.stderr)
        return 1
    root = pathlib.Path(args.root)
    release = "-" not in args.version
    new_metainfo = None
    try:
        manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
        lock = (root / "Cargo.lock").read_text(encoding="utf-8")
        name, new_manifest = bump_manifest(manifest, args.version)
        new_lock = bump_lock(lock, name, args.version)
        if release:
            metainfo = (root / METAINFO).read_text(encoding="utf-8")
            today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
            new_metainfo = bump_metainfo(metainfo, args.version, today)
    except (OSError, BumpError) as error:
        print(f"version-bump: {error_text(error)}", file=sys.stderr)
        return 1
    # Every new text is made before the first write, so a file of the wrong
    # form leaves every file as it was. A write can still fail, such as on a
    # full disk; the files written before it then hold the new version, and
    # the message names them, so that they can be put back by hand.
    writes = [("Cargo.toml", new_manifest), ("Cargo.lock", new_lock),
              ("VERSION", args.version + "\n")]
    if new_metainfo is not None:
        writes.append((str(METAINFO), new_metainfo))
    written = []
    for name, text in writes:
        try:
            (root / name).write_text(text, encoding="utf-8")
        except OSError as error:
            print(f"version-bump: cannot write {name}: {error.strerror or error}; "
                  f"written before it: {', '.join(written) or 'none'}", file=sys.stderr)
            return 1
        written.append(name)
    if new_metainfo is not None:
        print(f"version-bump: Cargo.toml, Cargo.lock, VERSION and {METAINFO} hold "
              f"{args.version}")
    else:
        print(f"version-bump: Cargo.toml, Cargo.lock and VERSION hold {args.version}; "
              f"{METAINFO} is left as it is for a version with a label")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
