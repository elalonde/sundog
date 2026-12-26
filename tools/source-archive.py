#!/usr/bin/env python3
"""Write the source archive of a release, with every crate in it.

The archive is dist/sundog-<version>-source.tar.gz, with the version that the
file VERSION holds. It has one top folder, sundog-<version>/, which holds the
files of the tree, the source of every crate that Cargo.lock names in the
folder vendor/, and a .cargo/config.toml that sends cargo to that folder in
place of crates.io and the git repositories. So the archive builds, and runs
make check, with no network: the libcosmic crates come from git, and a build
from a plain copy of the tree would have to fetch them. The archive is also
how the source of the libraries under the Mozilla Public License is offered.

The files of the tree are the ones git tracks when the tree is a clone, so
that nothing left lying around in a working tree goes into a release. A tree
that is no clone, such as an unpacked archive, gives the files that its
.gitignore does not hide, as the comment lint lists them. Owner names and IDs
are left out of the archive, since they say nothing about the source.

usage: source-archive.py [--root DIR] [--output-dir DIR]

--root names the tree (the default is the tree this tool is in) and
--output-dir the folder for the archive (the default is dist/ of the tree);
the tests use both. An archive of the same name is replaced, and nothing is
left in the output folder when a step fails.

Exit 0 with the path of the archive on the last line; 1 with the reason.
"""

import argparse
import importlib.util
import io
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "lib"))

import comment_lint  # noqa: E402

# The version tool writes the file VERSION, so this tool takes its form of a
# version and its error text from there. The hyphen in that tool's file name
# rules out a plain import.
_spec = importlib.util.spec_from_file_location("version_bump",
                                               ROOT / "tools" / "version-bump.py")
version_bump = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(version_bump)

DIRECTORY_LINE = re.compile(r'^directory = ".*"$', re.MULTILINE)
PLAIN_CONFIG = """\
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
"""
CONFIG_HEAD = """\
# Written by tools/source-archive.py when this archive was made. Cargo takes
# every crate from the folder vendor/ beside this folder, in place of
# crates.io and the git repositories, so that the archive builds with no
# network access.

"""


class ArchiveError(Exception):
    """A step of making the archive failed; the text says which and why."""


def tree_files(root):
    """List the files of the tree, as paths relative to root."""
    if not (root / ".git").exists():
        return comment_lint.walked_files(root)
    result = subprocess.run(["git", "-C", str(root), "ls-files", "-z"],
                            capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise ArchiveError(f"git ls-files failed: {result.stderr.strip()}")
    names = sorted(name for name in result.stdout.split("\0") if name)
    # A tracked file deleted in the working tree has nothing to archive.
    return [name for name in names if os.path.lexists(root / name)]


def vendor(root, folder):
    """Copy every crate of Cargo.lock into folder; return the cargo config for it."""
    result = subprocess.run(["cargo", "vendor", "--locked", "--versioned-dirs",
                             "--manifest-path", str(root / "Cargo.toml"), str(folder)],
                            cwd=root, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        lines = result.stderr.strip().splitlines() or ["no output"]
        raise ArchiveError(f"cargo vendor failed: {' '.join(lines[-6:])}")
    config, count = DIRECTORY_LINE.subn('directory = "vendor"', result.stdout)
    if count == 0 and not (folder.is_dir() and any(folder.iterdir())):
        # A crate with no dependencies gets no config from cargo vendor; the
        # replacement of crates.io alone keeps the build off the network.
        folder.mkdir(parents=True, exist_ok=True)
        config, count = PLAIN_CONFIG, 1
    if count != 1:
        raise ArchiveError("cargo vendor printed a config without exactly one "
                           "directory line")
    return CONFIG_HEAD + config.strip() + "\n"


def anonymous(info):
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def write_archive(path, top, root, names, vendored, config):
    with tarfile.open(path, "w:gz", compresslevel=6) as tar:
        for name in names:
            tar.add(root / name, arcname=f"{top}/{name}", recursive=False,
                    filter=anonymous)
        tar.add(vendored, arcname=f"{top}/vendor", filter=anonymous)
        data = config.encode("utf-8")
        info = anonymous(tarfile.TarInfo(f"{top}/.cargo/config.toml"))
        info.size = len(data)
        info.mode = 0o644
        info.mtime = int(time.time())
        tar.addfile(info, io.BytesIO(data))


def main(argv):
    parser = argparse.ArgumentParser(prog="source-archive.py")
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("--output-dir")
    args = parser.parse_args(argv)
    root = pathlib.Path(args.root).resolve()
    output_dir = pathlib.Path(args.output_dir) if args.output_dir else root / "dist"
    # The crates and the archive are first written under target/, which is
    # on the same disk as dist/, so that the finished archive is moved into
    # place in one step and a failed run leaves no partial file in dist/.
    work = root / "target" / "source-archive"
    try:
        version = (root / "VERSION").read_text(encoding="utf-8").strip()
        if not version_bump.VERSION_FORM.fullmatch(version):
            raise ArchiveError(f"VERSION does not hold a version: {version!r}")
        top = f"sundog-{version}"
        names = tree_files(root)
        if "Cargo.toml" not in names:
            raise ArchiveError("the tree has no Cargo.toml")
        shutil.rmtree(work, ignore_errors=True)
        work.mkdir(parents=True)
        config = vendor(root, work / "vendor")
        partial = work / f"{top}-source.tar.gz"
        write_archive(partial, top, root, names, work / "vendor", config)
        output_dir.mkdir(parents=True, exist_ok=True)
        final = output_dir / partial.name
        shutil.move(partial, final)
    except (OSError, ArchiveError, tarfile.TarError) as error:
        print(f"source-archive: {version_bump.error_text(error)}", file=sys.stderr)
        return 1
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print(f"source-archive: {len(names)} files of the tree and the vendored crates in")
    print(final)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
