//! 이름 검사·해시 — 순수 함수.

use crate::{DriveError, Result};

/// 드라이브 항목 이름을 로컬 경로 한 칸으로 써도 되는지 본다.
///
/// 드라이브는 이름에 `/` 나 `..` 를 허용하므로 그대로 로컬 경로에 붙이면 루트 밖으로 나갈 수 있다.
/// 그래서 경로 구분자·`.`/`..`·제어 문자·Windows 에서 못 쓰는 글자와 이름, 끝의 점·빈칸을 거절한다
/// (두 OS 에서 같은 결과가 나오게 — 리눅스에서도 Windows 규칙을 따른다).
pub fn check_name(name: &str) -> Result<()> {
    let bad = |why: &str| Err(DriveError::BadName(format!("'{name}' — {why}")));
    if name.is_empty() {
        return bad("빈 이름");
    }
    if name == "." || name == ".." {
        return bad("상위·현재 폴더 표시");
    }
    if name.len() > 255 {
        return bad("너무 긴 이름");
    }
    if let Some(c) = name.chars().find(|c| {
        c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return bad(&format!("쓸 수 없는 글자 {c:?}"));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return bad("끝이 점이나 빈칸");
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return bad("Windows 예약 이름");
    }
    Ok(())
}

/// MD5 를 소문자 16진수로 — 드라이브의 `md5Checksum` 과 비교한다.
pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    let digest = Md5::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 드라이브 검색식(`q`)의 문자열 리터럴 안에 넣을 수 있게 `\` 와 `'` 를 이스케이프한다.
pub(crate) fn escape_query(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

/// URL 퍼센트 인코딩 (RFC 3986 unreserved 외 전부).
pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 퍼센트 디코딩 (`+` 는 빈칸). 잘못된 `%` 는 그대로 둔다.
pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_escape_the_root_are_rejected() {
        for bad in [
            "", ".", "..", "a/b", "a\\b", "CON", "nul.txt", "com1", "x:", "a?", "end.", "end ",
            "a\u{0}b",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        for good in ["slime.png", "숲 타일", ".hidden", "COM", "COMX.png", "a..b"] {
            assert!(check_name(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn md5_matches_known_value() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn query_and_url_escaping() {
        assert_eq!(escape_query(r"it's \"), r"it\'s \\");
        assert_eq!(percent_encode("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(percent_decode("a%20b+c%2Fd%zz%"), "a b c/d%zz%");
        assert_eq!(percent_decode(&percent_encode("숲 타일?&=")), "숲 타일?&=");
    }
}
