// SPDX-License-Identifier: BUSL-1.1
//! What a file from another computer is called on this one.

use std::ffi::OsString;

use crate::address::Name;

/// The longest name that this computer's file systems take, in the units that they count: 255, on most.
const LONGEST: usize = 255;

/// The name `name` has here, the `nth` time that it is tried: with a number from the second on, as the ones before it are
/// taken, and `end` after it.
pub(crate) fn here(name: &Name, nth: usize, end: &str) -> OsString {
    #[cfg(windows)]
    return on_windows(name.as_bytes(), nth, end).into();
    #[cfg(not(windows))]
    std::os::unix::ffi::OsStringExt::from_vec(on_unix(name.as_bytes(), nth, end))
}

/// Where a name's extension starts, with its dot, if it has one: not at the start, as in `.profile`.
fn extension<T: PartialEq>(name: &[T], dot: &T) -> usize {
    match name.iter().rposition(|it| it == dot) {
        Some(at) if at > 0 => at,
        _ => name.len(),
    }
}

/// The number that is put in a name the `nth` time.
fn number(nth: usize) -> String {
    if nth == 1 {
        String::new()
    } else {
        format!(" ({nth})")
    }
}

#[cfg(any(not(windows), test))]
fn on_unix(name: &[u8], nth: usize, end: &str) -> Vec<u8> {
    let (stem, extension) = name.split_at(extension(name, &b'.'));
    let number = number(nth);
    let room = LONGEST.saturating_sub(number.len() + end.len());
    // One whose extension fills it is cut as if it had none.
    let (stem, extension) = if extension.len() < room {
        (stem, extension)
    } else {
        (name, &b""[..])
    };
    let stem = &stem[..stem.len().min(room - extension.len())];
    [stem, number.as_bytes(), extension, end.as_bytes()].concat()
}

/// Windows can't have some characters in a name, some names of its own, or a dot or a space at the end. Each such
/// character is written as `%` and two digits, and so is each byte of what isn't text.
#[cfg(any(windows, test))]
fn on_windows(name: &[u8], nth: usize, end: &str) -> String {
    let mut whole = String::new();
    let escaped = |byte: u8| format!("%{byte:02X}");
    let device = is_device(name);
    for chunk in name.utf8_chunks() {
        for c in chunk.valid().chars() {
            let never = c.is_ascii_control() || r#"\/:*?"<>|"#.contains(c);
            match u8::try_from(c) {
                Ok(byte) if never || (device && whole.is_empty()) => whole.push_str(&escaped(byte)),
                _ => whole.push(c),
            }
        }
        whole.extend(chunk.invalid().iter().copied().map(escaped));
    }
    if whole.ends_with(['.', ' '])
        && let Some(last) = whole.pop()
    {
        whole.push_str(if last == '.' { "%2E" } else { "%20" });
    }

    let (stem, extension) = whole.split_at(extension(whole.as_bytes(), &b'.'));
    let units = |text: &str| text.encode_utf16().count();
    let number = number(nth);
    let room = LONGEST.saturating_sub(units(&number) + units(end));
    let (stem, extension) = if units(extension) < room {
        (stem, extension)
    } else {
        (&*whole, "")
    };
    let mut left = room - units(extension);
    let fits = |c: &char| {
        let fits = c.len_utf16() <= left;
        left = left.saturating_sub(c.len_utf16());
        fits
    };
    let stem: String = stem.chars().take_while(fits).collect();
    let name = format!("{stem}{number}{extension}{end}");
    // Where it was cut can be after a dot or a space too.
    match name.trim_end_matches(['.', ' ']) {
        "" => "_".to_owned(),
        name => name.to_owned(),
    }
}

/// Whether Windows takes a name for one of its devices, whatever extension it has.
#[cfg(any(windows, test))]
fn is_device(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name).to_uppercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let numbered = |port: &str| {
        let mut rest = stem.strip_prefix(port).unwrap_or_default().chars();
        let number = rest.next().is_some_and(|c| "0123456789¹²³".contains(c));
        number && rest.next().is_none()
    };
    let named = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    named.contains(&stem) || numbered("COM") || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_extension_when_it_gets_a_number_or_is_cut() {
        let long = |n: usize| "a".repeat(n);
        for (name, nth, end, is) in [
            ("beach.jpg", 1, "", "beach.jpg".to_owned()),
            ("beach.jpg", 1, ".part", "beach.jpg.part".to_owned()),
            ("beach.jpg", 2, "", "beach (2).jpg".to_owned()),
            ("beach.jpg", 12, ".part", "beach (12).jpg.part".to_owned()),
            (".profile", 2, "", ".profile (2)".to_owned()),
            ("a.tar.gz", 2, "", "a.tar (2).gz".to_owned()),
            ("notes", 3, "", "notes (3)".to_owned()),
            (&long(255), 1, "", long(255)),
            (&long(255), 1, ".part", long(250) + ".part"),
            (&(long(251) + ".jpg"), 2, "", long(247) + " (2).jpg"),
            (
                &format!("a.{}", long(254)),
                2,
                "",
                format!("a.{} (2)", long(249)),
            ),
            (
                &format!("..{}", long(254)),
                1,
                "",
                format!("..{}", long(253)),
            ),
        ] {
            let unix = on_unix(name.as_bytes(), nth, end);
            assert_eq!(String::from_utf8(unix).expect("text"), is);
            assert_eq!(on_windows(name.as_bytes(), nth, end), is);
        }
    }

    #[test]
    fn a_name_that_windows_cant_have_is_written_so_that_it_can() {
        for (name, is) in [
            (&b"notes: today?"[..], "notes%3A today%3F"),
            (b"a\\b", "a%5Cb"),
            (b"a*\"<>|\n", "a%2A%22%3C%3E%7C%0A"),
            (b"ends.", "ends%2E"),
            (b"ends ", "ends%20"),
            (b"CON", "%43ON"),
            (b"aux.txt", "%61ux.txt"),
            (b"nul .txt", "%6Eul .txt"),
            (b"com1", "%63om1"),
            ("LPT².log".as_bytes(), "%4CPT².log"),
            (b"CONSOLE", "CONSOLE"),
            (b"com", "com"),
            (b"com10", "com10"),
            (b"\xffa\xc3", "%FFa%C3"),
            ("é 🌊.jpg".as_bytes(), "é 🌊.jpg"),
        ] {
            assert_eq!(on_windows(name, 1, ""), is);
        }
        // Cut after a space, and of nothing but spaces.
        let cut = on_windows(format!("{} tail", "a".repeat(254)).as_bytes(), 1, "");
        assert_eq!(cut, "a".repeat(254));
        assert_eq!(on_windows(&[b' '; 300], 1, ""), "_");
        // Each of these is two of the units that Windows counts, and isn't cut in half.
        let waves = "🌊".repeat(200);
        let cut = on_windows(waves.as_bytes(), 1, "");
        assert_eq!(cut, "🌊".repeat(127));
    }

    #[test]
    fn a_name_that_isnt_text_is_kept_where_it_can_be() {
        assert_eq!(on_unix(b"\xff.txt", 2, ""), b"\xff (2).txt");
    }
}
