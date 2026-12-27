//! Checks of the Debian package that `make package` builds with
//! `tools/deb.py`: the files that the tool stages, their modes and owners,
//! the control file, the Debian packages and the C library that the program
//! needs, the paths of the Flatpak that the package must not name, the mark
//! that tells the About page how the program was packaged, and the check
//! for dpkg-deb that comes before the long build of the bundle.
//!
//! The tests call the functions of the tool on folders and files that they
//! make themselves, from the tree and from a stand-in for the program of the
//! Flatpak build, with no dpkg-deb, no Flatpak and no network. The stand-in
//! is a copy of the debug program with `flatpak` written into its mark, as
//! the Flatpak build gives it; it needs the same libraries and the same
//! versions of the C library as the program of the bundle.

#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/make.rs"]
mod make;
#[path = "common/read.rs"]
mod read;
#[path = "common/scratch.rs"]
mod scratch;
#[path = "common/walk.rs"]
mod walk;

use command::run;
use common::{ROOT, product_path};
use make::make;
use read::read;
use scratch::{scratch, write};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use walk::files_under;

/// The debug program that cargo built for these tests.
const DEBUG_PROGRAM: &str = env!("CARGO_BIN_EXE_cosmic-ext-applet-sundog");
const PACKAGE: &str = "cosmic-ext-applet-sundog";
const PROGRAM: &str = "usr/bin/cosmic-ext-applet-sundog";
const APP_ID: &str = "io.github.elalonde.sundog";
/// The bytes that start the mark of the program, and the size of the field
/// after them.
const MARK_START: &[u8] = b"sundog-package=";
const FIELD_SIZE: usize = 17;

/// The line that a host without dpkg-deb gets.
const MISSING_DPKG: &str = "package: dpkg-deb is missing; it builds the Debian package \
                            (Debian and Ubuntu have it in the package dpkg)";

/// The Depends line of the program of the bundle of the first dev version of
/// 1.1.0, which the debug program shares.
const DEPENDS: &str = "libc6 (>= 2.39), libgcc-s1, libxkbcommon0, libwayland-client0, \
                       libx11-6, libx11-xcb1, libxcb1, libxi6, libxkbcommon-x11-0";

/// The library names that the program of that bundle holds as text: every
/// name of the tool's table but that of the dynamic loader, which only the
/// dynamic section names.
const TEXT_NAMES: [&str; 10] = [
    "libX11-xcb.so.1",
    "libX11.so.6",
    "libXi.so.6",
    "libc.so.6",
    "libgcc_s.so.1",
    "libm.so.6",
    "libwayland-client.so.0",
    "libxcb.so.1",
    "libxkbcommon-x11.so.0",
    "libxkbcommon.so.0",
];

/// The symbol versions that the program of that bundle needs, by library.
fn release_versions() -> Value {
    json!({
        "libxkbcommon.so.0": ["V_0.5.0"],
        "libgcc_s.so.1": ["GCC_3.0", "GCC_3.3", "GCC_4.2.0"],
        "libm.so.6": ["GLIBC_2.2.5", "GLIBC_2.27", "GLIBC_2.29", "GLIBC_2.35"],
        "libc.so.6": [
            "GLIBC_2.2.5", "GLIBC_2.3", "GLIBC_2.3.2", "GLIBC_2.3.4", "GLIBC_2.4",
            "GLIBC_2.7", "GLIBC_2.9", "GLIBC_2.14", "GLIBC_2.15", "GLIBC_2.16",
            "GLIBC_2.17", "GLIBC_2.18", "GLIBC_2.25", "GLIBC_2.28", "GLIBC_2.29",
            "GLIBC_2.30", "GLIBC_2.32", "GLIBC_2.33", "GLIBC_2.34", "GLIBC_2.39"
        ],
        "ld-linux-x86-64.so.2": ["GLIBC_2.3"],
    })
}

/// Each file of the package: its path in the package, the file of the tree
/// with its bytes (none for the program), and its mode.
fn package_files() -> Vec<(String, Option<String>, u32)> {
    let mut files = vec![
        (PROGRAM.to_owned(), None, 0o755),
        (
            format!("usr/share/applications/{APP_ID}.desktop"),
            Some(format!("data/{APP_ID}.desktop")),
            0o644,
        ),
        (
            format!("usr/share/metainfo/{APP_ID}.metainfo.xml"),
            Some(format!("data/{APP_ID}.metainfo.xml")),
            0o644,
        ),
    ];
    for size in ["scalable", "16x16", "24x24"] {
        let icon = format!("icons/hicolor/{size}/apps/{APP_ID}.svg");
        files.push((
            format!("usr/share/{icon}"),
            Some(format!("data/{icon}")),
            0o644,
        ));
    }
    for name in [
        "LICENSE",
        "THIRD-PARTY.md",
        "THIRD-PARTY-NOTICES",
        "SOURCE-OFFER",
    ] {
        let path = format!("usr/share/doc/{PACKAGE}/{name}");
        files.push((path, Some(name.to_owned()), 0o644));
    }
    files
}

/// Every entry of a package folder, by its path from the folder, with
/// whether it is a folder and its mode.
fn package_entries() -> BTreeMap<String, (bool, u32)> {
    let mut entries = BTreeMap::new();
    for (path, _, mode) in package_files() {
        for parent in Path::new(&path).ancestors().skip(1) {
            if !parent.as_os_str().is_empty() {
                entries.insert(parent.display().to_string(), (true, 0o755));
            }
        }
        entries.insert(path, (false, mode));
    }
    entries.insert("DEBIAN".to_owned(), (true, 0o755));
    entries.insert("DEBIAN/control".to_owned(), (false, 0o644));
    entries
}

/// Every entry under `folder`, by its path from the folder, with whether it
/// is a folder and its mode.
fn entries_in(folder: &Path) -> BTreeMap<String, (bool, u32)> {
    fn walk(top: &Path, folder: &Path, entries: &mut BTreeMap<String, (bool, u32)>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            let relative = path.strip_prefix(top).unwrap().display().to_string();
            entries.insert(relative, (metadata.is_dir(), metadata.mode() & 0o7777));
            if metadata.is_dir() {
                walk(top, &path, entries);
            }
        }
    }
    let mut entries = BTreeMap::new();
    walk(folder, folder, &mut entries);
    entries
}

/// The Python that calls one function of the tool: the path of the tool,
/// the name of the function and its arguments as a JSON list. It prints the
/// result as JSON, with each set as a sorted list, and exits 3 with the
/// reason when the function stops with the tool's own failure. A function
/// of its own, replace_bytes, writes a text in place of each run of another
/// one of the same length in a file, for a program that a test changes.
const DRIVER: &str = r#"
import importlib.util, json, mmap, sys
spec = importlib.util.spec_from_file_location("deb", sys.argv[1])
deb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(deb)

def replace_bytes(path, old, new):
    old, new = old.encode("latin-1"), new.encode("latin-1")
    assert len(old) == len(new)
    count = 0
    with open(path, "r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        at = data.find(old)
        while at >= 0:
            data[at:at + len(new)] = new
            count += 1
            at = data.find(old, at + len(new))
    return count

name = sys.argv[2]
function = replace_bytes if name == "replace_bytes" else getattr(deb, name)
try:
    result = function(*json.loads(sys.argv[3]))
except deb.Fail as failure:
    print(failure, file=sys.stderr)
    sys.exit(3)
print(json.dumps(result, default=sorted))
"#;

/// Calls the function `name` of the tool with `arguments`, a JSON list, and
/// returns its result, or the reason when the function stops with the
/// tool's own failure. Any other error of the Python fails the test.
#[track_caller]
fn call(name: &str, arguments: Value) -> Result<Value, String> {
    let done = run(Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(DRIVER)
        .arg(product_path("tools/deb.py"))
        .arg(name)
        .arg(arguments.to_string()));
    match done.status.code() {
        Some(0) => Ok(serde_json::from_str(&done.stdout).unwrap()),
        Some(3) => Err(done.stderr),
        _ => panic!(
            "{name}{arguments} failed, {}:\n{}",
            done.status,
            done.text()
        ),
    }
}

/// Calls `name` as `call` does and fails the test when it fails.
#[track_caller]
fn passes(name: &str, arguments: Value) -> Value {
    call(name, arguments.clone()).unwrap_or_else(|reason| panic!("{name}{arguments}: {reason}"))
}

/// Calls `name` as `call` does, fails the test when it passes, and returns
/// the reason.
#[track_caller]
fn fails(name: &str, arguments: Value) -> String {
    match call(name, arguments.clone()) {
        Ok(result) => panic!("{name}{arguments} passed with {result}"),
        Err(reason) => reason,
    }
}

/// A sorted list of texts from a JSON result.
fn texts(value: &Value) -> Vec<String> {
    let mut texts: Vec<String> = value
        .as_array()
        .unwrap()
        .iter()
        .map(|text| text.as_str().unwrap().to_owned())
        .collect();
    texts.sort();
    texts
}

/// Where the field of the mark starts in the program at `path`.
fn field_offset(path: &Path) -> u64 {
    passes("mark_offset", json!([path])).as_u64().unwrap()
}

/// The field of the mark of the program at `path`.
fn field_of(path: &Path) -> Vec<u8> {
    let mut file = std::fs::File::open(path).unwrap();
    file.seek(SeekFrom::Start(field_offset(path))).unwrap();
    let mut field = vec![0; FIELD_SIZE];
    file.read_exact(&mut field).unwrap();
    field
}

/// A field of the mark that holds `value` and then NUL bytes.
fn field(value: &[u8]) -> Vec<u8> {
    let mut field = value.to_vec();
    field.resize(FIELD_SIZE, 0);
    field
}

/// Writes `value` into the field of the mark of the program at `path`.
fn write_field(path: &Path, value: &[u8]) {
    let offset = field_offset(path);
    let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start(offset)).unwrap();
    file.write_all(&field(value)).unwrap();
}

/// Adds `bytes` at the end of the file at `path`.
fn append(path: &Path, bytes: &[u8]) {
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(bytes).unwrap();
}

/// The stand-in for the program of the Flatpak build, made once for all
/// the tests of this file.
fn stand_in() -> &'static Path {
    static STAND_IN: OnceLock<PathBuf> = OnceLock::new();
    STAND_IN.get_or_init(|| {
        let path = scratch("deb-stand-in").join(PACKAGE);
        std::fs::copy(DEBUG_PROGRAM, &path).unwrap();
        write_field(&path, b"flatpak");
        path
    })
}

/// A copy of the stand-in of its own for a test that changes it, at
/// `program` in the scratch folder `name`.
///
/// The copy is as large as the debug program, hundreds of megabytes, so
/// the folder is removed when the copy is dropped at the end of its test,
/// also when the test fails, instead of staying under target/tmp until
/// the next run.
struct OwnCopy {
    program: PathBuf,
}

impl Drop for OwnCopy {
    fn drop(&mut self) {
        // A folder that cannot be removed only costs disk; the test's own
        // result stays the one that counts.
        let _ = std::fs::remove_dir_all(self.program.parent().unwrap());
    }
}

/// Copies the stand-in into the new scratch folder `name`.
fn stand_in_copy(name: &str) -> OwnCopy {
    let program = scratch(name).join(PACKAGE);
    std::fs::copy(stand_in(), &program).unwrap();
    OwnCopy { program }
}

/// The package folder that the tool stages from the tree and the stand-in,
/// made once for all the tests of this file, and the file name that the
/// staging gives the package.
fn staged() -> &'static (PathBuf, String) {
    static STAGED: OnceLock<(PathBuf, String)> = OnceLock::new();
    STAGED.get_or_init(|| {
        let folder = scratch("deb-staged").join("root");
        let name = passes("stage", json!([ROOT, stand_in(), folder]));
        (folder, name.as_str().unwrap().to_owned())
    })
}

/// The control file of the staged folder.
fn staged_control() -> String {
    std::fs::read_to_string(staged().0.join("DEBIAN/control")).unwrap()
}

/// A package folder whose files are links to the files of the staged
/// folder and whose control file holds `control`, so that a check can read
/// a changed control file with no copy of the program.
fn linked_folder(name: &str, control: &str) -> PathBuf {
    let folder = scratch(name);
    for (path, _, _) in package_files() {
        let link = folder.join(&path);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(staged().0.join(&path), link).unwrap();
    }
    write(&folder.join("DEBIAN/control"), control);
    folder
}

/// The fields of a control file, in their order, with the lines that go
/// on a field joined to it.
fn control_fields(control: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in control.lines() {
        if line.starts_with(' ') {
            let value = &mut fields.last_mut().unwrap().1;
            value.push('\n');
            value.push_str(line);
        } else {
            let (name, value) = line.split_once(": ").unwrap();
            fields.push((name.to_owned(), value.to_owned()));
        }
    }
    fields
}

/// The control file `control` with the value of `field` replaced.
fn with_field(control: &str, field: &str, value: &str) -> String {
    let fields = control_fields(control);
    assert!(fields.iter().any(|(name, _)| name == field), "{field}");
    fields
        .iter()
        .map(|(name, old)| format!("{name}: {}\n", if name == field { value } else { old }))
        .collect()
}

/// The version of Cargo.toml of the tree, as Debian writes it.
fn tree_version() -> String {
    env!("CARGO_PKG_VERSION").replacen('-', "~", 1)
}

// The tool stages the package from the tree and the stand-in: the folder
// holds exactly the files of the package and the folders above them, each
// with its mode, and the control file alone in its control part; every
// file but the program has the bytes of its file of the tree; the tool's
// own checks of the entries and the modes pass on it.
#[test]
fn staged_folder_holds_exactly_the_files_of_the_package_with_their_modes() {
    let (folder, _) = staged();
    assert_eq!(entries_in(folder), package_entries());
    let top = std::fs::metadata(folder).unwrap().permissions().mode() & 0o7777;
    assert_eq!(top, 0o755, "the top folder of the package");
    for (path, source, _) in package_files() {
        if let Some(source) = source {
            let staged = std::fs::read(folder.join(&path)).unwrap();
            assert!(
                staged == std::fs::read(product_path(&source)).unwrap(),
                "{path}"
            );
        }
    }
    passes("check_entries", json!([folder]));
    passes("check_modes", json!([folder]));
}

/// A package folder of small files with every entry and mode of the
/// package, in the scratch folder `name`, for the checks of the entries
/// and the modes.
fn small_folder(name: &str) -> PathBuf {
    let folder = scratch(name);
    for (path, (is_folder, mode)) in package_entries() {
        let entry = folder.join(&path);
        if is_folder {
            std::fs::create_dir_all(&entry).unwrap();
        } else {
            write(&entry, "bytes\n");
        }
        std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    folder
}

/// Sets the mode of `path` under `folder`.
fn set_mode(folder: &Path, path: &str, mode: u32) {
    std::fs::set_permissions(folder.join(path), std::fs::Permissions::from_mode(mode)).unwrap();
}

// The checks of the entries and the modes pass a folder with exactly the
// entries and modes of the package, and fail it with the metainfo file
// missing, with a maintainer script added, with an icon of mode 0755 and
// with the program of mode 0644, each time naming the entry.
#[test]
fn entry_and_mode_checks_refuse_a_missing_file_a_script_and_a_wrong_mode() {
    let folder = small_folder("deb-small-folder");
    passes("check_entries", json!([folder]));
    passes("check_modes", json!([folder]));

    let metainfo = format!("usr/share/metainfo/{APP_ID}.metainfo.xml");
    let kept = folder.join("kept.xml");
    std::fs::rename(folder.join(&metainfo), &kept).unwrap();
    assert!(fails("check_entries", json!([folder])).contains(&metainfo));
    std::fs::rename(&kept, folder.join(&metainfo)).unwrap();

    let script = folder.join("DEBIAN/postinst");
    write(&script, "#!/bin/sh\n");
    assert!(fails("check_entries", json!([folder])).contains("DEBIAN/postinst"));
    std::fs::remove_file(&script).unwrap();
    passes("check_entries", json!([folder]));

    let icon = format!("usr/share/icons/hicolor/scalable/apps/{APP_ID}.svg");
    set_mode(&folder, &icon, 0o755);
    assert!(fails("check_modes", json!([folder])).contains(&icon));
    set_mode(&folder, &icon, 0o644);
    set_mode(&folder, PROGRAM, 0o644);
    assert!(fails("check_modes", json!([folder])).contains(PROGRAM));
    set_mode(&folder, PROGRAM, 0o755);
    passes("check_modes", json!([folder]));
}

/// Makes the tar file `name` in `folder` of the files of its folder `files`,
/// each of the user and group root with the number 0, and adds to it the
/// file `extra` of the user that `extra_owner` gives as name:number.
fn make_tar(folder: &Path, name: &str, extra_owner: &str) -> PathBuf {
    let tar = folder.join(name);
    let all_root = ["--owner=root:0", "--group=root:0"];
    run(Command::new("tar")
        .arg("-cf")
        .arg(&tar)
        .args(all_root)
        .arg("-C")
        .arg(folder.join("files"))
        .arg("."))
    .passed();
    run(Command::new("tar")
        .arg("-rf")
        .arg(&tar)
        .arg(format!("--owner={extra_owner}"))
        .arg("--group=root:0")
        .arg("-C")
        .arg(folder)
        .arg("extra"))
    .passed();
    tar
}

// The owner check reads each entry of a tar file that the test makes: one
// whose entries all have the uid 0, the gid 0 and the names root passes;
// one with an entry of uid 1000 that keeps the name root fails, and so
// does one with an entry of uid 0 whose user name is sundog.
#[test]
fn owner_check_takes_only_entries_of_root_by_number_and_by_name() {
    let folder = scratch("deb-tar-owners");
    write(&folder.join("files/usr/bin/program"), "program\n");
    write(&folder.join("extra"), "extra\n");
    let root = make_tar(&folder, "root.tar", "root:0");
    passes("check_tar_owners", json!([root]));
    let by_number = make_tar(&folder, "by-number.tar", "root:1000");
    assert!(fails("check_tar_owners", json!([by_number])).contains("(1000:0)"));
    let by_name = make_tar(&folder, "by-name.tar", "sundog:0");
    assert!(fails("check_tar_owners", json!([by_name])).contains("sundog:root"));
}

// The ELF reader finds the C library among the libraries that the dynamic
// section of the debug program names, and the text of the program holds
// the ten library names of the program of the bundle; so the line that the
// tool makes, from the program and from those names, is the Depends line
// of that program, and the staged control file has it.
#[test]
fn depends_names_the_package_of_every_library_that_the_program_loads() {
    let (needed, _) = elf(DEBUG_PROGRAM);
    assert!(needed.contains(&"libc.so.6".to_owned()), "{needed:?}");
    assert_eq!(
        texts(&passes("text_names", json!([DEBUG_PROGRAM]))),
        TEXT_NAMES
    );

    let mut names: Vec<&str> = TEXT_NAMES.to_vec();
    names.push("ld-linux-x86-64.so.2");
    assert_eq!(
        passes("depends_line", json!([names, "GLIBC_2.39"])),
        DEPENDS
    );
    assert_eq!(passes("program_depends", json!([stand_in()])), DEPENDS);
    let fields = control_fields(&staged_control());
    assert!(
        fields.contains(&("Depends".to_owned(), DEPENDS.to_owned())),
        "{fields:?}"
    );
}

/// The libraries that the program at `path` needs, and the versions it
/// needs of each, as the tool's ELF reader gives them.
fn elf(path: impl AsRef<Path>) -> (Vec<String>, Value) {
    let read = passes("read_elf", json!([path.as_ref()]));
    (texts(&read[0]), read[1].clone())
}

// The scan of bytes that the test makes, each name followed by a NUL byte
// unless the case says other: a versioned name counts and the name of a
// development link does not; a digit right after a name lengthens it into
// a name of no package, which stops the line; a name that symbol names run
// into counts as the name of the table that the match ends with.
#[test]
fn name_scan_takes_the_longest_match_and_the_name_it_ends_with() {
    let folder = scratch("deb-name-scan");
    let scan = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        texts(&passes("text_names", json!([path])))
    };
    assert_eq!(
        scan("versioned", b"libwayland-client.so.0\0"),
        ["libwayland-client.so.0"]
    );
    assert!(scan("link", b"libwayland-client.so\0").is_empty());
    let touching = scan("touching", b"libX11.so.62024");
    assert_eq!(touching, ["libX11.so.62024"]);
    let reason = fails("depends_line", json!([touching, "GLIBC_2.39"]));
    assert!(reason.contains("libX11.so.62024"), "{reason}");
    assert_eq!(
        scan("symbols", b"XkbGetXlibControlslibXi.so.6\0"),
        ["libXi.so.6"]
    );
}

// The check of Depends passes the staged control file, and fails one whose
// Depends lacks the package of the keyboard library or holds a package
// that the program does not need.
#[test]
fn depends_check_refuses_a_missing_or_an_extra_package() {
    let (folder, _) = staged();
    passes("check_depends", json!([folder]));
    let control = staged_control();
    let lacking = DEPENDS.replace(", libxkbcommon0,", ",");
    let extra = format!("{DEPENDS}, libfoo1");
    for (name, depends) in [
        ("deb-depends-lacking", lacking),
        ("deb-depends-extra", extra),
    ] {
        let folder = linked_folder(name, &with_field(&control, "Depends", &depends));
        let reason = fails("check_depends", json!([folder]));
        assert!(reason.contains(&depends), "{reason}");
    }
}

// A program that holds a library name with no Debian package in the
// tool's table, here libfoo.so.1 added to the end of a copy of the
// stand-in, stops the staging with a reason that names the library.
#[test]
fn a_library_with_no_package_stops_the_staging() {
    let copy = stand_in_copy("deb-unknown-library");
    let program = &copy.program;
    append(program, b"\0libfoo.so.1\0");
    let folder = program.parent().unwrap().join("root");
    let reason = fails("stage", json!([ROOT, program, folder]));
    assert!(reason.contains("libfoo.so.1"), "{reason}");
}

/// `versions` with `name` added to the versions of `library`.
fn with_version(versions: &Value, library: &str, name: &str) -> Value {
    let mut versions = versions.clone();
    let list = versions
        .as_object_mut()
        .unwrap()
        .entry(library)
        .or_insert(json!([]));
    list.as_array_mut().unwrap().push(json!(name));
    versions
}

// The check of the C library passes the versions of the program of the
// bundle with the Depends line of that program; it fails them with
// GLIBC_2.40 added, with a Depends line that gives an older C library,
// with a version of the keyboard library outside its list, with
// GLIBC_PRIVATE for the C library and with any version of a library that
// has no list. The versions compare as numbers, so GLIBC_2.39 is newer
// than GLIBC_2.4, and the ELF reader finds the versions of the C library
// and of libgcc_s in the debug program.
#[test]
fn c_library_versions_compare_as_numbers_up_to_glibc_2_39() {
    let (_, read) = elf(DEBUG_PROGRAM);
    assert!(
        texts(&read["libc.so.6"]).contains(&"GLIBC_2.2.5".to_owned()),
        "{read}"
    );
    assert!(
        texts(&read["libgcc_s.so.1"]).contains(&"GCC_4.2.0".to_owned()),
        "{read}"
    );

    let versions = release_versions();
    passes("check_versions", json!([versions, DEPENDS]));
    let newer = with_version(&versions, "libc.so.6", "GLIBC_2.40");
    let depends = DEPENDS.replace("2.39", "2.40");
    assert!(fails("check_versions", json!([newer, depends])).contains("GLIBC_2.40"));
    let older = DEPENDS.replace("2.39", "2.34");
    assert!(fails("check_versions", json!([versions, older])).contains("2.34"));
    for (library, name) in [
        ("libxkbcommon.so.0", "V_1.8.0"),
        ("libc.so.6", "GLIBC_PRIVATE"),
        ("libxcb.so.1", "XCB_1.0"),
    ] {
        let reason = fails(
            "check_versions",
            json!([with_version(&versions, library, name), DEPENDS]),
        );
        assert!(
            reason.contains(name) && reason.contains(library),
            "{reason}"
        );
    }
    let newest = passes(
        "newest_glibc",
        json!([{"libc.so.6": ["GLIBC_2.39", "GLIBC_2.4"]}]),
    );
    assert_eq!(newest, "GLIBC_2.39");
}

// A copy of the debug program whose string table names GLIBC_2.40 in
// place of GLIBC_2.34, a name of the same length, needs a C library newer
// than that of Pop!_OS 24.04, and the check of the C library fails it.
#[test]
fn a_program_that_needs_glibc_2_40_fails_the_check() {
    let copy = stand_in_copy("deb-glibc-2-40");
    let program = &copy.program;
    let replaced = passes(
        "replace_bytes",
        json!([program, "\0GLIBC_2.34\0", "\0GLIBC_2.40\0"]),
    );
    assert!(replaced.as_u64().unwrap() >= 1);
    let (_, versions) = elf(program);
    let depends = DEPENDS.replace("2.39", "2.40");
    assert!(fails("check_versions", json!([versions, depends])).contains("GLIBC_2.40"));
}

// The staged control file holds the fields of the package in their order,
// with the version of Cargo.toml as Debian writes it, the size of the
// staged files in KiB with each file rounded up, the summary of the
// metainfo file as the first line of the description, and the developer
// of the metainfo file with a mail address as its maintainer; the tool's
// check of the control file passes it.
#[test]
fn control_file_holds_its_fields_in_order() {
    let (folder, name) = staged();
    let fields = control_fields(&staged_control());
    let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Package",
            "Version",
            "Architecture",
            "Maintainer",
            "Installed-Size",
            "Depends",
            "Section",
            "Priority",
            "Homepage",
            "Description",
        ]
    );
    let value = |field: &str| {
        let found = fields.iter().find(|(name, _)| name == field);
        found.unwrap().1.clone()
    };
    let size: u64 = package_files()
        .iter()
        .map(|(path, _, _)| {
            std::fs::metadata(folder.join(path))
                .unwrap()
                .len()
                .div_ceil(1024)
        })
        .sum();
    assert_eq!(value("Package"), PACKAGE);
    assert_eq!(value("Version"), tree_version());
    assert_eq!(value("Architecture"), "amd64");
    assert_eq!(value("Installed-Size"), size.to_string());
    assert_eq!(value("Section"), "x11");
    assert_eq!(value("Priority"), "optional");
    assert_eq!(value("Homepage"), "https://github.com/elalonde/sundog");
    let metainfo = read(&format!("data/{APP_ID}.metainfo.xml"));
    let summary = "Weather and alerts in the panel";
    assert!(metainfo.contains(&format!("<summary>{summary}</summary>")));
    let description = value("Description");
    let mut lines = description.lines();
    assert_eq!(lines.next(), Some(summary));
    let rest: Vec<&str> = lines.collect();
    assert!((1..=4).contains(&rest.len()), "{description}");
    assert!(
        rest.iter().all(|line| line.starts_with(' ')),
        "{description}"
    );
    let developer = "the Sundog authors";
    assert!(metainfo.contains(&format!("<name>{developer}</name>")));
    let maintainer = value("Maintainer");
    let address = maintainer
        .strip_prefix(&format!("{developer} <"))
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or_else(|| panic!("{maintainer}"));
    assert!(
        address.contains('@') && !address.ends_with(".invalid"),
        "{maintainer}"
    );
    assert!(!address.ends_with("@invalid"), "{maintainer}");
    assert_eq!(*name, format!("{PACKAGE}_{}_amd64.deb", tree_version()));
    passes("check_control", json!([folder, ROOT, name]));
}

// The version comes from Cargo.toml of the tree that the test makes, and
// not from its file VERSION, which the test sets to another version: a
// version with a label has ~ in place of its -, in the control file and in
// the file name, and a version with no label stays as it is.
#[test]
fn version_is_the_one_of_cargo_with_a_tilde_before_its_label() {
    let tree = scratch("deb-version");
    write(&tree.join("VERSION"), "9.9.9\n");
    for (version, debian) in [("1.1.0-dev1", "1.1.0~dev1"), ("1.1.0", "1.1.0")] {
        let manifest = format!("[package]\nname = \"{PACKAGE}\"\nversion = \"{version}\"\n");
        write(&tree.join("Cargo.toml"), &manifest);
        assert_eq!(passes("debian_version", json!([tree])), debian);
        let name = format!("{PACKAGE}_{debian}_amd64.deb");
        assert_eq!(passes("file_name", json!([debian])), name);
    }
}

// The check of the control file fails a control file whose version
// differs from that of Cargo.toml in one character, and one whose
// Installed-Size is one less than the size of the files.
#[test]
fn control_check_refuses_a_wrong_version_and_a_wrong_size() {
    let (_, name) = staged();
    let control = staged_control();
    let fields = control_fields(&control);
    let field = |wanted: &str| {
        fields
            .iter()
            .find(|(name, _)| name == wanted)
            .unwrap()
            .1
            .clone()
    };
    let mut version = field("Version");
    let last = version.pop().unwrap();
    version.push(if last == '9' { '8' } else { '9' });
    let size: u64 = field("Installed-Size").parse().unwrap();
    for (folder, field, value) in [
        ("deb-control-version", "Version", version),
        ("deb-control-size", "Installed-Size", (size - 1).to_string()),
    ] {
        let folder = linked_folder(folder, &with_field(&control, field, &value));
        let reason = fails("check_control", json!([folder, ROOT, name]));
        assert!(reason.contains(field), "{reason}");
    }
}

// The check for paths of the Flatpak passes the bytes that the test makes,
// the source file name /rustc/src/app/mod.rs and the text /applet, each
// followed by a NUL byte, with the desktop entry and the metainfo file of
// the tree. It finds /app/share/sundog added to the end of a copy of the
// debug program, and /app as the last bytes of a copy, and fails a desktop
// entry that starts /app/bin/cosmic-ext-applet-sundog. No source file of
// the product names a path that starts with /app.
#[test]
fn no_path_of_the_flatpak_reaches_the_package() {
    let folder = scratch("deb-app-paths");
    let made = folder.join("made");
    std::fs::write(&made, b"/rustc/src/app/mod.rs\0/applet\0").unwrap();
    let desktop = product_path(&format!("data/{APP_ID}.desktop"));
    let metainfo = product_path(&format!("data/{APP_ID}.metainfo.xml"));
    assert_eq!(passes("app_paths", json!([made])), json!([]));
    passes("check_no_app", json!([made, desktop, metainfo]));

    let copy = stand_in_copy("deb-app-program");
    let program = &copy.program;
    let size = std::fs::metadata(program).unwrap().len();
    for tail in [&b"/app/share/sundog"[..], b"/app"] {
        append(program, tail);
        let found = passes("app_paths", json!([program]));
        assert!(found.as_array().unwrap().contains(&json!(size)), "{found}");
        assert!(
            fails("check_no_app", json!([program, desktop, metainfo])).contains(&size.to_string())
        );
        std::fs::OpenOptions::new()
            .write(true)
            .open(program)
            .unwrap()
            .set_len(size)
            .unwrap();
    }

    let entry = read(&format!("data/{APP_ID}.desktop"));
    let exec = format!("Exec={PACKAGE}");
    assert!(entry.contains(&exec), "{entry}");
    let moved = folder.join("moved.desktop");
    write(
        &moved,
        &entry.replace(&exec, &format!("Exec=/app/bin/{PACKAGE}")),
    );
    assert!(fails("check_no_app", json!([made, moved, metainfo])).contains("moved.desktop"));

    let named: Vec<PathBuf> = files_under(&product_path("src"))
        .into_iter()
        .filter(|file| String::from_utf8_lossy(&std::fs::read(file).unwrap()).contains("\"/app"))
        .collect();
    assert!(named.is_empty(), "{named:?}");
}

// The debug program holds its mark exactly once, and its field holds no
// value, since `make check` sets no package for its build.
#[test]
fn debug_program_holds_one_mark_with_no_value() {
    assert_eq!(
        passes("mark_field", json!([DEBUG_PROGRAM])),
        "00".repeat(FIELD_SIZE)
    );
}

/// Where two files of the same size differ, as the spans of bytes.
fn differences(first: &Path, second: &Path) -> Vec<(u64, u64)> {
    let size = std::fs::metadata(first).unwrap().len();
    assert_eq!(size, std::fs::metadata(second).unwrap().len());
    let mut one = std::io::BufReader::new(std::fs::File::open(first).unwrap());
    let mut other = std::io::BufReader::new(std::fs::File::open(second).unwrap());
    let mut spans: Vec<(u64, u64)> = Vec::new();
    let (mut a, mut b) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    let mut at = 0;
    while at < size {
        let length = (size - at).min(1 << 20) as usize;
        one.read_exact(&mut a[..length]).unwrap();
        other.read_exact(&mut b[..length]).unwrap();
        if a[..length] != b[..length] {
            for index in 0..length {
                if a[index] != b[index] {
                    let byte = at + index as u64;
                    match spans.last_mut() {
                        Some(span) if span.1 == byte => span.1 = byte + 1,
                        _ => spans.push((byte, byte + 1)),
                    }
                }
            }
        }
        at += length as u64;
    }
    spans
}

// The staging writes deb into the field of the mark of its copy of the
// program, and changes no other byte; the stand-in itself keeps flatpak.
#[test]
fn staging_marks_its_copy_of_the_program_as_the_debian_package() {
    let (folder, _) = staged();
    let program = folder.join(PROGRAM);
    assert_eq!(field_of(&program), field(b"deb"));
    assert_eq!(field_of(stand_in()), field(b"flatpak"));
    let offset = field_offset(stand_in());
    for (start, end) in differences(&program, stand_in()) {
        assert!(
            start >= offset && end <= offset + FIELD_SIZE as u64,
            "{start}..{end}"
        );
    }
}

// The staging stops with the tool's failure for a program whose mark holds
// no value or already holds deb, since neither is the program of the
// Flatpak build, and for a program that holds the mark twice, since the
// About page would read the copy that the tool did not change.
#[test]
fn staging_takes_only_a_program_marked_by_the_flatpak_build() {
    let copy = stand_in_copy("deb-mark-cases");
    let program = &copy.program;
    let folder = program.parent().unwrap().join("root");
    for value in [&b""[..], b"deb"] {
        write_field(program, value);
        assert!(fails("stage", json!([ROOT, program, folder])).contains("not flatpak"));
    }
    write_field(program, b"flatpak");
    let mut second = MARK_START.to_vec();
    second.extend(field(b"flatpak"));
    append(program, &second);
    assert!(fails("stage", json!([ROOT, program, folder])).contains("more than once"));
}

/// The path of `program` in a folder of the caller's PATH.
fn on_path(program: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|folder| folder.join(program))
        .find(|file| file.is_file())
        .unwrap_or_else(|| panic!("{program} is not on the PATH"))
}

// With a PATH of the test's own stand-ins that holds python3 and the
// programs that the bundle's build starts, but no dpkg-deb, `make package`
// in a copy of the tree fails with the one line that says so, followed only
// by make's own line that names the target, and never starts the stand-in
// of flatpak-builder. The tool's check with the same PATH exits 1 with the
// same line alone.
#[test]
fn a_host_without_dpkg_deb_stops_make_package_before_the_bundle() {
    let scratch = scratch("deb-no-dpkg");
    let tree = scratch.join("tree");
    for file in [
        "Makefile",
        "VERSION",
        "Cargo.toml",
        "tools/deb.py",
        "tools/flatpak.sh",
        "tools/cache-dir.sh",
    ] {
        std::fs::create_dir_all(tree.join(file).parent().unwrap()).unwrap();
        std::fs::copy(product_path(file), tree.join(file)).unwrap();
    }
    let stand_ins = scratch.join("stand-ins");
    std::fs::create_dir_all(&stand_ins).unwrap();
    for program in ["python3", "make", "realpath", "dirname", "mkdir", "cp"] {
        std::os::unix::fs::symlink(on_path(program), stand_ins.join(program)).unwrap();
    }
    let record = scratch.join("flatpak-builder-started");
    for (program, body) in [
        ("flatpak", "exit 0".to_owned()),
        ("bwrap", "exit 0".to_owned()),
        (
            "flatpak-builder",
            format!("echo started > '{}'\nexit 1", record.display()),
        ),
    ] {
        let path = stand_ins.join(program);
        write(&path, &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let environment = |command: &mut Command| {
        command
            .env("PATH", &stand_ins)
            .env("HOME", scratch.join("home"))
            .env("SUNDOG_CACHE_DIR", scratch.join("cache"));
    };

    let mut package = make(&tree);
    environment(package.arg("package"));
    let done = run(&mut package);
    assert_eq!(done.status.code(), Some(2), "{}", done.text());
    let lines: Vec<&str> = done.stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{}", done.stderr);
    assert_eq!(lines[0], MISSING_DPKG);
    assert!(
        lines[1].starts_with("make") && lines[1].contains("package"),
        "{}",
        lines[1]
    );
    assert!(!record.exists(), "the build of the bundle started");

    let mut check = Command::new(stand_ins.join("python3"));
    environment(check.arg(tree.join("tools/deb.py")).arg("check"));
    let done = run(&mut check);
    assert_eq!(done.status.code(), Some(1), "{}", done.text());
    assert_eq!(done.stderr, format!("{MISSING_DPKG}\n"));
}

// In a copy of the tree that holds the tool, Cargo.toml and a small
// program with the mark of the Flatpak build, but none of the files that
// the package takes from the tree, the staging of `deb.py package` cannot
// copy the first of them. The tool exits 1 with one line that starts with
// its name and gives the error of the missing file, and with no traceback.
#[test]
fn a_missing_file_of_the_tree_stops_the_tool_with_one_line() {
    let scratch = scratch("deb-missing-file");
    let tree = scratch.join("tree");
    for file in ["Cargo.toml", "tools/deb.py"] {
        std::fs::create_dir_all(tree.join(file).parent().unwrap()).unwrap();
        std::fs::copy(product_path(file), tree.join(file)).unwrap();
    }
    let mut program = b"program\0".to_vec();
    program.extend(MARK_START);
    program.extend(field(b"flatpak"));
    let built = tree.join("target/flatpak/build/files/bin").join(PACKAGE);
    std::fs::create_dir_all(built.parent().unwrap()).unwrap();
    std::fs::write(&built, program).unwrap();
    let stand_ins = scratch.join("stand-ins");
    std::fs::create_dir_all(&stand_ins).unwrap();
    std::os::unix::fs::symlink(on_path("python3"), stand_ins.join("python3")).unwrap();
    let dpkg = stand_ins.join("dpkg-deb");
    write(&dpkg, "#!/bin/sh\nexit 0\n");
    std::fs::set_permissions(&dpkg, std::fs::Permissions::from_mode(0o755)).unwrap();

    let done = run(Command::new(stand_ins.join("python3"))
        .arg(tree.join("tools/deb.py"))
        .arg("package")
        .env("PATH", &stand_ins));
    assert_eq!(done.status.code(), Some(1), "{}", done.text());
    assert!(!done.stderr.contains("Traceback"), "{}", done.stderr);
    let lines: Vec<&str> = done.stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{}", done.stderr);
    assert!(lines[0].starts_with("deb: "), "{}", lines[0]);
    assert!(
        lines[0].contains("No such file or directory"),
        "{}",
        lines[0]
    );
}

// The check of the package starts the unpacked program in the headless
// sway check with the Denver place and its saved forecast and with a home
// of its own, a run that needs no pointer helper; and no line of the tool
// asks cargo for a build profile, since the bundle's build is the one
// build of the release.
#[test]
fn package_check_starts_the_program_in_sway_and_builds_nothing() {
    let tool = read("tools/deb.py");
    for text in ["sway-check.sh", "--own-home", "--from-disk"] {
        assert!(tool.contains(text), "{text}");
    }
    for (number, line) in tool.lines().enumerate() {
        assert!(
            !line.contains("--release") && !line.contains("--profile"),
            "tools/deb.py:{}: {line}",
            number + 1
        );
    }
}
