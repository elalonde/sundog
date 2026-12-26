#!/bin/bash
# Report how complete each translated catalog is, one line per language:
#
#   catalog <tag>: <n> of <m> entries, <k> unknown, <l> lines that do not parse
#
# m is the number of English messages, n the messages of the catalog that
# English has too, k the messages that English lacks, and l the lines that a
# Fluent parser refuses. A catalog that is not UTF-8 prints
# "catalog <tag>: not UTF-8" instead, since none of its lines can be read.
#
# The step only reports and always exits 0: a gap or a fault in a translated
# catalog never fails the build, because the applet shows the English text
# for any message that such a catalog lacks or cannot format. A contributor's
# half-done catalog must not block anyone else's build. The English catalog
# itself is checked strictly by the test suite, not here.
#
# usage: catalog-report.sh [<folder>]    The folder holds one sub-folder per
# language tag, each with a sundog.ftl; it defaults to the one at the root of
# the tree. Folders whose name is no language tag, or that hold no catalog,
# are skipped, as the applet skips them.
set -uo pipefail

here=$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")
folder=${1:-$here/../i18n}

python3 "$here/catalog-report.py" "$folder" || echo "catalog report: the report could not run"
exit 0
