//! How the running binary was packaged, as the About page of the popup
//! says it.
//!
//! The value lives in a mark inside the binary: the 15 bytes
//! `sundog-package=` and then a field of 17 bytes that holds the value
//! followed by NUL bytes. The build writes the value of the environment
//! variable `SUNDOG_PACKAGE` into the field, and a packer can write another
//! value into the field of its own copy of a finished binary. So the Debian
//! package takes the very binary of the Flatpak build and only changes its
//! mark, instead of building the release a second time. `tools/deb.py` is
//! that packer.

/// The length of the mark: the bytes that start it and its field.
const MARK_SIZE: usize = 32;
/// Where the field starts in the mark, after the bytes that start it.
const FIELD_START: usize = 15;

/// The mark of this binary. Its field holds the value of `SUNDOG_PACKAGE`
/// at build time, or no value when the build set none.
static MARK: [u8; MARK_SIZE] = mark(option_env!("SUNDOG_PACKAGE"));

/// The mark for a build `value`. A value longer than 16 bytes would leave
/// the field no NUL byte to end it, so it gives a field with no value, as a
/// value of no package does.
const fn mark(value: Option<&str>) -> [u8; MARK_SIZE] {
    let start = b"sundog-package=";
    let mut bytes = [0u8; MARK_SIZE];
    let mut index = 0;
    while index < FIELD_START {
        bytes[index] = start[index];
        index += 1;
    }
    if let Some(value) = value {
        let value = value.as_bytes();
        if value.len() < MARK_SIZE - FIELD_START {
            let mut index = 0;
            while index < value.len() {
                bytes[FIELD_START + index] = value[index];
                index += 1;
            }
        }
    }
    bytes
}

/// The package value of the running binary, as its mark holds it now.
pub fn value() -> Option<&'static str> {
    static READ: std::sync::OnceLock<[u8; MARK_SIZE]> = std::sync::OnceLock::new();
    // The read is volatile so that the compiler keeps the bytes of the mark
    // in the file and never puts the build's value into the code: a packer
    // that changes the field would otherwise change nothing that runs.
    let mark = READ.get_or_init(|| {
        // SAFETY: MARK is a static array of plain bytes, so a pointer to it
        // is valid, aligned and points at initialized bytes.
        unsafe { std::ptr::read_volatile(&MARK) }
    });
    field_value(&mark[FIELD_START..])
}

/// The value that the field of a mark holds: its bytes before the first NUL
/// byte. An empty value, or bytes that are no UTF-8 text, give no value.
pub fn field_value(field: &[u8]) -> Option<&str> {
    let end = field
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(field.len());
    match std::str::from_utf8(&field[..end]) {
        Ok("") | Err(_) => None,
        Ok(value) => Some(value),
    }
}

/// The text for a package value. The Flatpak build sets `flatpak`; `deb` is
/// what the Debian package writes into its copy. A build that sets nothing,
/// an empty value or any other value is a build from source, so that a typo
/// in a packaging script never claims a package that does not exist.
// It takes the value as an argument, rather than reading it, so that a test
// can check each value without a build of its own.
pub fn text(value: Option<&str>) -> String {
    match value {
        // A product name, which stays as it is in every language.
        Some("flatpak") => "Flatpak".to_owned(),
        Some("deb") => crate::i18n::fl!("about-package-debian"),
        _ => crate::i18n::fl!("about-package-source"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each value of the variable gives its text: the two packages by name,
    // and no value, an empty one or one of a package that this project does
    // not build, such as snap, the text of a build from source. Nothing is
    // matched by case or by a part of the word.
    #[test]
    fn each_value_of_the_package_variable_gives_its_text() {
        crate::i18n::testing::english();
        let cases = [
            (Some("flatpak"), "Flatpak"),
            (Some("deb"), "Debian package"),
            (None, "Built from source"),
            (Some(""), "Built from source"),
            (Some("snap"), "Built from source"),
            (Some("Flatpak"), "Built from source"),
            (Some("flatpak "), "Built from source"),
        ];
        for (value, expected) in cases {
            assert_eq!(text(value), expected, "{value:?}");
        }
    }

    /// A field of the mark that holds `value` and then NUL bytes.
    fn field(value: &[u8]) -> Vec<u8> {
        let mut field = value.to_vec();
        field.resize(MARK_SIZE - FIELD_START, 0);
        field
    }

    // A field as a packer writes it gives the text of its package: flatpak
    // the Flatpak, deb the Debian package. An empty field and bytes that
    // are no UTF-8 text give the text of a build from source.
    #[test]
    fn the_field_of_a_mark_gives_the_text_of_its_package() {
        crate::i18n::testing::english();
        let cases: [(&[u8], &str); 5] = [
            (b"flatpak", "Flatpak"),
            (b"deb", "Debian package"),
            (b"", "Built from source"),
            (b"\xff\xfe", "Built from source"),
            (b"deb\xff", "Built from source"),
        ];
        for (value, expected) in cases {
            assert_eq!(text(field_value(&field(value))), expected, "{value:?}");
        }
        // The value ends at the first NUL byte, whatever follows it.
        assert_eq!(field_value(b"deb\0flatpak\0\0\0\0\0\0"), Some("deb"));
    }

    // The mark starts with its 15 bytes and holds a value of up to 16 bytes
    // in its field, then NUL bytes; a longer value leaves the field empty,
    // so that the field always ends with a NUL byte.
    #[test]
    fn the_mark_holds_a_value_of_up_to_sixteen_bytes() {
        let flatpak = mark(Some("flatpak"));
        assert_eq!(&flatpak[..FIELD_START], b"sundog-package=");
        assert_eq!(flatpak[FIELD_START..], field(b"flatpak")[..]);
        let sixteen = "a".repeat(16);
        let longest = mark(Some(&sixteen));
        assert_eq!(field_value(&longest[FIELD_START..]), Some(sixteen.as_str()));
        assert_eq!(longest[MARK_SIZE - 1], 0);
        let seventeen = "a".repeat(17);
        assert_eq!(field_value(&mark(Some(&seventeen))[FIELD_START..]), None);
        assert_eq!(mark(None)[FIELD_START..], field(b"")[..]);
    }

    // The running test binary reads its own mark, which holds the value of
    // its build: `make check` sets none, so it holds no value there.
    #[test]
    fn the_binary_reads_the_value_of_its_build_from_its_mark() {
        assert_eq!(
            value(),
            option_env!("SUNDOG_PACKAGE")
                .filter(|value| { !value.is_empty() && value.len() <= 16 })
        );
    }
}
