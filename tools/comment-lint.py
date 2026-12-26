#!/usr/bin/env python3
"""Run the comment lint, with data and generated files read for private terms only.

The comment lint, lib/comment_lint.py, keeps private facts and the IDs of the
project's private records out of the product. Its private terms, such as host
names, come from a list outside the product, and it searches every file for
them. Its other patterns are meant for prose that people write: comments and
docs. Some files are neither, and the words in them are not ours to change:

- The recorded answers of the weather and place services and the results
  computed from them, under tests/data/. They hold the services' own field
  names, such as the geocoder's four numbered "admin" fields, which have the
  shape of an internal name, the short word with a digit that names a piece of
  work in the private records.
- Cargo.lock, which lists crate names made of a short word and a digit.
- THIRD-PARTY.md, which holds the licence texts of the dependencies word for
  word, with their authors' e-mail addresses and section numbers, and its
  copy THIRD-PARTY-NOTICES.
- The licence texts under tools/licence-texts/, which the licence tool copies
  into THIRD-PARTY.md and which must stay byte for byte as their authors
  published them, section numbers included.

The prose patterns would refuse those lines. The private terms check still
reads these files, so a private term can never hide in them; only the prose
patterns are skipped.

The catalogs of the languages other than English, each `<tag>/sundog.ftl`,
are not read at all. Their words belong to another language, where a common
word can match a private term or a prose pattern by chance, which is no
fault of the translation. The English catalog is read like the other files
of the tree, and every translated text starts from it.

usage: comment-lint.py [<root>]
"""

import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "lib"))

import comment_lint  # noqa: E402

GENERATED = {"Cargo.lock", "THIRD-PARTY.md", "THIRD-PARTY-NOTICES"}
DATA_FOLDERS = (pathlib.PurePosixPath("tests/data"), pathlib.PurePosixPath("tools/licence-texts"))

CATALOG_FILE = "sundog.ftl"
ENGLISH = "en"

_doc_lines = comment_lint.doc_lines
_listed_files = comment_lint.listed_files


def is_translation(name):
    path = pathlib.PurePosixPath(name)
    return path.name == CATALOG_FILE and path.parent.name != ENGLISH


def listed_files(root):
    return [name for name in _listed_files(root) if not is_translation(name)]


def is_data(path):
    path = pathlib.PurePath(path)
    return path.as_posix() in GENERATED or any(folder in path.parents for folder in DATA_FOLDERS)


def doc_lines(path, text):
    if is_data(path):
        return []
    return _doc_lines(path, text)


comment_lint.doc_lines = doc_lines
comment_lint.listed_files = listed_files

if __name__ == "__main__":
    sys.exit(comment_lint.main(sys.argv[1:]))
