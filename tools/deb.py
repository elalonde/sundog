#!/usr/bin/env python3
"""Build and check the Debian package of the applet.

The package is dist/cosmic-ext-applet-sundog_<version>_amd64.deb, for
Pop!_OS 24.04 and newer. It builds nothing: it takes the program that the
Flatpak build left in target/flatpak/build/files/bin/, which is the one
optimized build of a release and the program that the bundle's checks ran,
and changes one thing in its copy, the mark that tells the About page how
the program was packaged (src/package.rs). The other files come from the
tree. dpkg-deb packs the folder, and gives every entry the owner root
without root or fakeroot.

usage: deb.py tools | package | check

tools checks that dpkg-deb is there, so that make package stops before the
long Flatpak build on a host that could not pack its result. package stages
target/deb/root/ and moves the finished package into dist/ in one step, so a
failed run leaves no partial file there. check unpacks the package of dist/
under target/deb/check/ and checks its entries, their modes and owners, the
bytes of each file, the control file, the libraries and C library that the
program needs, that it names no path of the Flatpak's /app folder, and that
the unpacked program starts in the headless sway check.

Each check is a function of a folder, a program or a file, so the tests run
them on a folder they stage themselves, with no dpkg-deb and no Flatpak.

Exit 0 with one line when the step passes; 1 with the reason otherwise.
"""

import math
import mmap
import os
import pathlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent

PACKAGE = "cosmic-ext-applet-sundog"
APP_ID = "io.github.elalonde.sundog"
PROGRAM = f"usr/bin/{PACKAGE}"
CONTROL = "DEBIAN/control"

# Each file of the package: its path in the package, the file of the tree
# that gives its bytes (none for the program, which comes from the build),
# and its mode. The files under usr/share are the ones that the Flatpak
# installs under /app/share, at the same paths; only the licence and the
# notices move, to the folder where Debian keeps them for a package.
DOC = f"usr/share/doc/{PACKAGE}"
DESKTOP = f"usr/share/applications/{APP_ID}.desktop"
METAINFO = f"usr/share/metainfo/{APP_ID}.metainfo.xml"
FILES = [
    (PROGRAM, None, 0o755),
    (DESKTOP, f"data/{APP_ID}.desktop", 0o644),
    (METAINFO, f"data/{APP_ID}.metainfo.xml", 0o644),
] + [
    (f"usr/share/icons/hicolor/{size}/apps/{APP_ID}.svg",
     f"data/icons/hicolor/{size}/apps/{APP_ID}.svg", 0o644)
    for size in ("scalable", "16x16", "24x24")
] + [
    (f"{DOC}/{name}", name, 0o644)
    for name in ("LICENSE", "THIRD-PARTY.md", "THIRD-PARTY-NOTICES", "SOURCE-OFFER")
]
FOLDER_MODE = 0o755
CONTROL_MODE = 0o644

# The mark of the program: these bytes, then a field of 17 bytes with the
# value and NUL bytes after it. The Flatpak build writes flatpak; the
# package's copy says deb.
MARK_START = b"sundog-package="
FIELD_SIZE = 17
FLATPAK_FIELD = b"flatpak".ljust(FIELD_SIZE, b"\0")
DEB_FIELD = b"deb".ljust(FIELD_SIZE, b"\0")

MAINTAINER = "the Sundog authors <eric@lalonde.com>"
HOMEPAGE = "https://github.com/elalonde/sundog"
# The first line is the summary of the metainfo file; each line after it
# starts with a space, as a control file continues a field.
DESCRIPTION = (
    "Weather and alerts in the panel\n"
    " An applet for the COSMIC panel that shows the forecast and the alerts\n"
    " of the US National Weather Service, and the forecast of Open-Meteo."
)
FIELD_NAMES = [
    "Package", "Version", "Architecture", "Maintainer", "Installed-Size",
    "Depends", "Section", "Priority", "Homepage", "Description",
]

# The Debian package of each library that the program may load, in the
# order of the Depends line. A library that is not here stops the build, so
# that a new one never ships without its package. The X11 libraries are
# there because the toolkit loads them by name in an X11 session; every
# Pop!_OS desktop has them.
LIBRARIES = [
    (("libc.so.6", "libm.so.6", "ld-linux-x86-64.so.2"), "libc6"),
    (("libgcc_s.so.1",), "libgcc-s1"),
    (("libxkbcommon.so.0",), "libxkbcommon0"),
    (("libwayland-client.so.0",), "libwayland-client0"),
    (("libX11.so.6",), "libx11-6"),
    (("libX11-xcb.so.1",), "libx11-xcb1"),
    (("libxcb.so.1",), "libxcb1"),
    (("libXi.so.6",), "libxi6"),
    (("libxkbcommon-x11.so.0",), "libxkbcommon-x11-0"),
]
PACKAGE_OF = {name: package for names, package in LIBRARIES for name in names}
C_LIBRARY = LIBRARIES[0][0]
C_LIBRARY_PACKAGE = LIBRARIES[0][1]

# Only the C library's package carries a version in Depends. The symbol
# versions that the program needs of the other libraries are held to these
# lists instead, the ones of the libraries of Pop!_OS 24.04, so that a newer
# toolkit that needs a newer library stops the release here and not on a
# user's desktop. A list grows only after a look at that release.
VERSION_LISTS = {
    "libgcc_s.so.1": ("GCC_3.0", "GCC_3.3", "GCC_4.2.0"),
    "libxkbcommon.so.0": ("V_0.5.0",),
}
# The C library of Pop!_OS 24.04. The build's own C library can be newer;
# what counts is the newest symbol version that the program calls.
GLIBC_LIMIT = (2, 39)
GLIBC_VERSION = re.compile(r"GLIBC_([0-9]+)\.([0-9]+)(?:\.([0-9]+))?")

# A versioned library name held as text, the way the windowing libraries
# of the toolkit name the Wayland and X11 libraries they load at run time.
# A name that ends in .so alone is a development link and does not count.
# Rust keeps its texts with no end byte, so a name may touch the text
# before or after it; that can only make a match longer.
LIBRARY_NAME = re.compile(rb"lib[A-Za-z0-9_+-]+\.so(?:\.[0-9]+)+")

# A run of the bytes /app that ends a part of a path: /app/ or /app at the
# end of a text, but not /applet.
APP_PATH = re.compile(rb"/app(?![A-Za-z0-9_.-])")

MISSING_DPKG = ("package: dpkg-deb is missing; it builds the Debian package "
                "(Debian and Ubuntu have it in the package dpkg)")


class Fail(Exception):
    """A step that cannot go on, with the reason."""


def mapped(path):
    """Return the bytes of the file at path as a read-only memory map.

    The program of a debug build is hundreds of megabytes, so it is read
    through the map instead of into memory.
    """
    with open(path, "rb") as file:
        if os.fstat(file.fileno()).st_size == 0:
            raise Fail(f"{path} is empty")
        return mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ)


def build_program(root):
    """Return the path of the program that the Flatpak build left."""
    return pathlib.Path(root) / "target/flatpak/build/files/bin" / PACKAGE


def debian_version(root):
    """Return the Debian version of the program of the tree at root.

    It is the version of Cargo.toml, the one that the program itself shows,
    with the - before a label written as ~. Debian sorts 1.1.0~dev before
    1.1.0, so a release replaces the dev package; a - would be read as a
    Debian revision and sort after it.
    """
    path = pathlib.Path(root) / "Cargo.toml"
    try:
        version = tomllib.loads(path.read_text())["package"]["version"]
    except (OSError, tomllib.TOMLDecodeError, KeyError) as error:
        raise Fail(f"cannot read the version of {path}: {error}") from None
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?", version):
        raise Fail(f"{path} holds the version {version}, which is not <n>.<n>.<n>[-<label>]")
    return version.replace("-", "~", 1)


def file_name(version):
    """Return the file name of the package of the Debian version."""
    return f"{PACKAGE}_{version}_amd64.deb"


def mark_offset(path):
    """Return where the field of the mark starts in the program at path.

    The mark must be there exactly once: a packer that wrote into the wrong
    copy of two would leave the About page saying the old value.
    """
    data = mapped(path)
    first = data.find(MARK_START)
    if first < 0:
        raise Fail(f"{path} holds no mark of its package")
    if data.find(MARK_START, first + 1) >= 0:
        raise Fail(f"{path} holds the mark of its package more than once")
    return first + len(MARK_START)


def mark_field(path):
    """Return the field of the mark of the program at path, as hex digits."""
    offset = mark_offset(path)
    return mapped(path)[offset:offset + FIELD_SIZE].hex()


def read_elf(path):
    """Return the libraries that the program at path needs and their versions.

    The first part is the list of the DT_NEEDED names of its dynamic
    section; the second maps each library to the symbol versions that the
    program needs of it, from the section .gnu.version_r. The file is read
    as a 64-bit little-endian ELF file, the form of an amd64 program, with
    no binutils, whose output differs between versions.
    """
    data = mapped(path)
    if data[:6] != b"\x7fELF\x02\x01":
        raise Fail(f"{path} is no 64-bit little-endian ELF file")
    try:
        return elf_names(data)
    except (struct.error, IndexError, ValueError) as error:
        raise Fail(f"cannot read the ELF file {path}: {error}") from None


def elf_names(data):
    """Return what read_elf returns, from the bytes of the file."""
    (section_table,) = struct.unpack_from("<Q", data, 0x28)
    entry_size, count, names_index = struct.unpack_from("<HHH", data, 0x3A)
    # name, type, flags, address, offset, size, link, info, alignment, entry size
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, section_table + index * entry_size)
                for index in range(count)]

    def text(offset):
        end = data.find(b"\0", offset)
        if end < 0:
            raise ValueError(f"a name at byte {offset} has no end")
        return data[offset:end].decode("latin-1")

    names_at = sections[names_index][4]
    by_name = {text(names_at + section[0]): section for section in sections}
    dynamic = by_name.get(".dynamic")
    if dynamic is None:
        raise ValueError("the file has no section .dynamic")
    strings_at = sections[dynamic[6]][4]
    needed = []
    for offset in range(dynamic[4], dynamic[4] + dynamic[5], 16):
        tag, value = struct.unpack_from("<qQ", data, offset)
        if tag == 0:
            break
        if tag == 1:
            needed.append(text(strings_at + value))

    versions = {}
    needs = by_name.get(".gnu.version_r")
    if needs is not None:
        strings_at = sections[needs[6]][4]
        offset = needs[4]
        for _ in range(needs[7]):
            _, aux_count, library, aux, following = struct.unpack_from("<HHIII", data, offset)
            names = versions.setdefault(text(strings_at + library), [])
            aux_offset = offset + aux
            for _ in range(aux_count):
                _, _, _, name, aux_following = struct.unpack_from("<IHHII", data, aux_offset)
                names.append(text(strings_at + name))
                aux_offset += aux_following
            if following == 0:
                break
            offset += following
    return needed, versions


def program_versions(path):
    """Return the symbol versions that the program at path needs, by library."""
    return read_elf(path)[1]


def table_name(match):
    """Return the library name that a match of LIBRARY_NAME stands for.

    A match is its own name when the table has it. A match that ends with a
    name of the table stands for that name, the longest such one: the
    symbol names of a library can run straight into a name, as in
    XkbGetXlibControlslibXi.so.6. Any other match is its own name, which
    has no package and stops the build. A digit after a name lengthens its
    last part, which no name of the table ends with, so a touching text can
    stop the build but never give a wrong package.
    """
    if match in PACKAGE_OF:
        return match
    endings = [name for name in PACKAGE_OF if match.endswith(name)]
    return max(endings, key=len) if endings else match


def text_names(path):
    """Return the library names that the file at path holds as text."""
    return {table_name(found.group().decode("latin-1"))
            for found in LIBRARY_NAME.finditer(mapped(path))}


def glibc_version(name):
    """Return the numbers of a GLIBC_ version name, or None for another name."""
    found = GLIBC_VERSION.fullmatch(name)
    if found is None:
        return None
    return tuple(int(part) for part in found.groups() if part is not None)


def newest_glibc(versions):
    """Return the newest GLIBC_ version name among versions, by library.

    The versions compare part by part as numbers, so GLIBC_2.39 is newer
    than GLIBC_2.4.
    """
    names = [name for library in versions.values() for name in library
             if glibc_version(name) is not None]
    if not names:
        raise Fail("the program needs no GLIBC_ version, so it has no C library to depend on")
    return max(names, key=glibc_version)


def depends_line(names, newest):
    """Return the value of Depends for the library names and the newest GLIBC_ version.

    Each package comes once, in the order of the table, and only the C
    library's carries a version.
    """
    unknown = sorted(name for name in names if name not in PACKAGE_OF)
    if unknown:
        raise Fail(f"the program needs {', '.join(unknown)}, for which tools/deb.py "
                   "names no Debian package")
    packages = []
    for libraries, package in LIBRARIES:
        if any(name in names for name in libraries):
            if package == C_LIBRARY_PACKAGE:
                package += f" (>= {newest.removeprefix('GLIBC_')})"
            packages.append(package)
    return ", ".join(packages)


def program_depends(path):
    """Return the value of Depends that the program at path needs."""
    needed, versions = read_elf(path)
    return depends_line(set(needed) | text_names(path), newest_glibc(versions))


def installed_size(folder):
    """Return the Installed-Size of a package folder: KiB, each file rounded up."""
    return sum(math.ceil((pathlib.Path(folder) / path).stat().st_size / 1024)
               for path, _, _ in FILES)


def control_fields(version, size, depends):
    """Return the fields of the control file, in their order."""
    values = [PACKAGE, version, "amd64", MAINTAINER, str(size), depends,
              "x11", "optional", HOMEPAGE, DESCRIPTION]
    return list(zip(FIELD_NAMES, values))


def read_control(folder):
    """Return the fields of the control file of a package folder, in their order."""
    path = pathlib.Path(folder) / CONTROL
    fields = []
    for line in path.read_text().splitlines():
        if line.startswith(" ") and fields:
            name, value = fields[-1]
            fields[-1] = (name, f"{value}\n{line}")
        else:
            name, separator, value = line.partition(": ")
            if not separator:
                raise Fail(f"{path} holds the line {line!r}, which is no field")
            fields.append((name, value))
    return fields


def stage(root, program, folder):
    """Stage the package of the tree at root in folder, from program.

    The folder is made new. The program is copied with deb written into its
    mark, and every other file comes from the tree; each entry gets its mode
    whatever the umask of the account. Return the file name of the package.
    """
    root, folder = pathlib.Path(root), pathlib.Path(folder)
    version = debian_version(root)
    if not pathlib.Path(program).is_file():
        raise Fail(f"{program} is missing; tools/flatpak.sh package builds it")
    offset = mark_offset(program)
    field = mapped(program)[offset:offset + FIELD_SIZE]
    if field != FLATPAK_FIELD:
        raise Fail(f"the mark of {program} holds {field.rstrip(bytes(1))!r}, not flatpak: "
                   "it is not the program of the Flatpak build")
    if folder.exists():
        shutil.rmtree(folder)
    for path, source, mode in FILES:
        target = folder / path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(program if source is None else root / source, target)
        target.chmod(mode)
    with open(folder / PROGRAM, "r+b") as copy:
        copy.seek(offset)
        copy.write(DEB_FIELD)
    (folder / "DEBIAN").mkdir()
    for path in [folder, *(path for path in folder.rglob("*") if path.is_dir())]:
        path.chmod(FOLDER_MODE)
    fields = control_fields(version, installed_size(folder), program_depends(folder / PROGRAM))
    control = folder / CONTROL
    control.write_text("".join(f"{name}: {value}\n" for name, value in fields))
    control.chmod(CONTROL_MODE)
    return file_name(version)


def expected_entries():
    """Return the entries of a package folder, each with its mode."""
    entries = {"DEBIAN": FOLDER_MODE, CONTROL: CONTROL_MODE}
    for path, _, mode in FILES:
        entries[path] = mode
        for parent in pathlib.PurePath(path).parents:
            if str(parent) != ".":
                entries[str(parent)] = FOLDER_MODE
    return entries


def folder_entries(folder):
    """Return each entry under folder by its path from folder, with its kind."""
    folder = pathlib.Path(folder)
    entries = {}
    for path in folder.rglob("*"):
        kind = "folder" if path.is_dir() and not path.is_symlink() else "file"
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            kind = "other"
        entries[str(path.relative_to(folder))] = kind
    return entries


def check_entries(folder):
    """Check that the folder holds exactly the files and folders of the package.

    The control part holds the control file alone, since the package writes
    no file when it is installed and so needs no maintainer script.
    """
    expected = expected_entries()
    found = folder_entries(folder)
    missing = sorted(set(expected) - set(found))
    if missing:
        raise Fail(f"the package lacks {', '.join(missing)}")
    extra = sorted(set(found) - set(expected))
    if extra:
        raise Fail(f"the package holds {', '.join(extra)}, which is not one of its files")
    for path, kind in found.items():
        wanted = "folder" if expected[path] == FOLDER_MODE and path != PROGRAM else "file"
        if kind != wanted:
            raise Fail(f"{path} of the package is a {kind}, not a {wanted}")


def check_modes(folder):
    """Check the mode of the folder and of each entry under it."""
    folder = pathlib.Path(folder)
    entries = {".": FOLDER_MODE, **expected_entries()}
    for path, mode in entries.items():
        found = (folder / path).lstat().st_mode & 0o7777
        if found != mode:
            raise Fail(f"{path} of the package has the mode {found:04o}, not {mode:04o}")


def check_tar_owners(path):
    """Check that every entry of the tar file at path belongs to root:root.

    dpkg-deb unpacks a package as the account that runs it, so the owners
    are read from the parts of the package file itself.
    """
    with tarfile.open(path) as archive:
        for entry in archive:
            owner = (entry.uid, entry.gid, entry.uname, entry.gname)
            if owner != (0, 0, "root", "root"):
                raise Fail(f"the entry {entry.name} of {path} belongs to "
                           f"{entry.uname}:{entry.gname} ({entry.uid}:{entry.gid}), not root")


def same_bytes(first, second, skip=None):
    """Tell whether two files hold the same bytes, apart from the span skip."""
    one, other = mapped(first), mapped(second)
    if len(one) != len(other):
        return False
    start, end = skip if skip else (len(one), len(one))
    chunk = 1 << 24
    for spans in ((0, start), (end, len(one))):
        for at in range(spans[0], spans[1], chunk):
            stop = min(at + chunk, spans[1])
            if one[at:stop] != other[at:stop]:
                return False
    return True


def check_bytes(folder, root, program):
    """Check the bytes of each file of the package folder.

    Each file but the program has the bytes of its file of the tree. The
    program has the bytes of the build's program but for the field of its
    mark, which holds deb.
    """
    folder, root = pathlib.Path(folder), pathlib.Path(root)
    for path, source, _ in FILES:
        if source is not None and not same_bytes(folder / path, root / source):
            raise Fail(f"{path} of the package differs from {source} of the tree")
    offset = mark_offset(folder / PROGRAM)
    if mapped(folder / PROGRAM)[offset:offset + FIELD_SIZE] != DEB_FIELD:
        raise Fail("the mark of the packaged program does not hold deb")
    if not same_bytes(folder / PROGRAM, program, (offset, offset + FIELD_SIZE)):
        raise Fail(f"the packaged program differs from {program} in more than its mark")


def check_control(folder, root, name):
    """Check the fields of the control file and the file name of the package.

    Depends is checked against the program on its own.
    """
    version = debian_version(root)
    expected = dict(control_fields(version, installed_size(folder), ""))
    fields = read_control(folder)
    names = [field for field, _ in fields]
    if names != FIELD_NAMES:
        raise Fail(f"the control file has the fields {', '.join(names)}, "
                   f"not {', '.join(FIELD_NAMES)}")
    for field, value in fields:
        if field != "Depends" and value != expected[field]:
            raise Fail(f"the control file gives {field} as {value!r}, not {expected[field]!r}")
    if name != file_name(version):
        raise Fail(f"the package is named {name}, not {file_name(version)}")


def check_depends(folder):
    """Check that Depends names the packages that the program needs, and no other."""
    depends = dict(read_control(folder)).get("Depends")
    needed = program_depends(pathlib.Path(folder) / PROGRAM)
    if depends != needed:
        raise Fail(f"the control file gives Depends as {depends!r}, but the program needs {needed!r}")


def check_versions(versions, depends):
    """Check the symbol versions that the program needs, by library.

    No GLIBC_ version may be newer than the C library of Pop!_OS 24.04, and
    the C library's package in Depends carries the newest of them. The other
    libraries keep to their lists, and a library with no list may need no
    version at all.
    """
    for library, names in versions.items():
        for name in names:
            if library in C_LIBRARY:
                version = glibc_version(name)
                if version is None:
                    raise Fail(f"the program needs {name} of {library}, which is no GLIBC_ version")
                if version > GLIBC_LIMIT:
                    raise Fail(f"the program needs {name} of {library}, newer than GLIBC_2.39, "
                               "the C library of Pop!_OS 24.04")
            elif library in VERSION_LISTS:
                if name not in VERSION_LISTS[library]:
                    raise Fail(f"the program needs {name} of {library}, which is not in "
                               "the list of its versions")
            else:
                raise Fail(f"the program needs {name} of {library}, a library with no list "
                           "of versions")
    wanted = f"{C_LIBRARY_PACKAGE} (>= {newest_glibc(versions).removeprefix('GLIBC_')})"
    given = [part for part in depends.split(", ") if part.split(" ")[0] == C_LIBRARY_PACKAGE]
    if given != [wanted]:
        raise Fail(f"Depends gives the C library as {', '.join(given) or 'nothing'}, not {wanted}")


def app_paths(path):
    """Return where the file at path holds an /app path that is no source file name.

    A library keeps the names of its source files for its panic messages,
    and a file of a folder src/app/ gives the bytes src/app/; any other
    /app path would point into the Flatpak, which the package does not have.
    """
    data = mapped(path)
    return [found.start() for found in APP_PATH.finditer(data)
            if data[max(found.start() - 3, 0):found.start()] != b"src"]


def check_no_app(program, desktop, metainfo):
    """Check that neither the program nor the files COSMIC reads name /app."""
    found = app_paths(program)
    if found:
        raise Fail(f"{program} names an /app path at byte {', '.join(map(str, found))}")
    for path in (desktop, metainfo):
        if b"/app" in pathlib.Path(path).read_bytes():
            raise Fail(f"{path} names /app")


def run(command, what):
    """Run command and return; fail with what and its output when it fails."""
    done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if done.returncode != 0:
        raise Fail(f"{what} failed with exit {done.returncode}:\n{done.stdout.rstrip()}")
    return done.stdout


def require_dpkg():
    """Stop with the line that says so when dpkg-deb is missing."""
    if shutil.which("dpkg-deb") is None:
        print(MISSING_DPKG, file=sys.stderr)
        sys.exit(1)


def package(root):
    """Stage and pack the package, and move it into dist/."""
    work = root / "target/deb"
    if work.exists():
        shutil.rmtree(work)
    name = stage(root, build_program(root), work / "root")
    run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", work / "root", work / name],
        "dpkg-deb")
    (root / "dist").mkdir(exist_ok=True)
    os.replace(work / name, root / "dist" / name)
    print(f"deb: built dist/{name}")


def check(root):
    """Unpack the package of dist/ and run every check on it."""
    name = file_name(debian_version(root))
    built = root / "dist" / name
    if not built.is_file():
        raise Fail(f"there is no package dist/{name}; make package builds it")
    work = root / "target/deb"
    folder = work / "check"
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)
    run(["dpkg-deb", "-x", built, folder], "dpkg-deb -x")
    run(["dpkg-deb", "-e", built, folder / "DEBIAN"], "dpkg-deb -e")
    check_entries(folder)
    check_modes(folder)
    for part in ("fsys", "ctrl"):
        tar = work / f"check-{part}.tar"
        with open(tar, "wb") as out:
            done = subprocess.run(["dpkg-deb", f"--{part}-tarfile", built], stdout=out)
        if done.returncode != 0:
            raise Fail(f"dpkg-deb --{part}-tarfile failed with exit {done.returncode}")
        check_tar_owners(tar)
    program = folder / PROGRAM
    check_bytes(folder, root, build_program(root))
    check_control(folder, root, name)
    check_depends(folder)
    check_versions(program_versions(program), dict(read_control(folder))["Depends"])
    check_no_app(program, folder / DESKTOP, folder / METAINFO)
    # The program has to start outside the sandbox, read its settings and
    # its saved forecast from the XDG folders of the run and show the saved
    # temperature. That run presses no edge of the button, so it needs no
    # pointer helper, which only make sway-check builds.
    run([root / "tools/sway-check.sh", "--own-home", "--from-disk", program],
        "the sway check of the unpacked program")
    print(f"deb: dist/{name} passes its checks")


def main(arguments):
    step = arguments[0] if len(arguments) == 1 else None
    if step not in ("tools", "package", "check"):
        print("usage: deb.py tools | package | check", file=sys.stderr)
        return 1
    require_dpkg()
    try:
        if step == "package":
            package(ROOT)
        elif step == "check":
            check(ROOT)
    # A file of the tree or of the build that is missing or cannot be read,
    # or a part of the package that is no tar file, stops the step with its
    # reason on one line, as the tool's own failures do, and not with a
    # traceback.
    except (Fail, OSError, tarfile.TarError) as failure:
        print(f"deb: {failure}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
