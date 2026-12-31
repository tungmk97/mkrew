//! Hashes of a text.

use std::fmt::Write as _;

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use super::Row;

const WEAK: &str = "not for security";

fn hex<D: Digest>(bytes: &[u8]) -> String {
    let mut out = String::new();
    for byte in D::digest(bytes).iter() {
        // Writing to a `String` cannot fail.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Every hash of `bytes`, the usual one first.
pub fn digests(bytes: &[u8]) -> Vec<Row> {
    let weak = |label, value| Row {
        note: Some(WEAK.to_owned()),
        ..Row::new(label, value)
    };
    vec![
        Row::new("SHA-256", hex::<Sha256>(bytes)),
        Row::new("SHA-512", hex::<Sha512>(bytes)),
        weak("SHA-1", hex::<Sha1>(bytes)),
        weak("MD5", hex::<Md5>(bytes)),
    ]
}

/// The row that `expected` names, its case and outer white space ignored.
pub fn matching(rows: &[Row], expected: &str) -> Option<usize> {
    let expected = expected.trim();
    rows.iter()
        .position(|row| row.value.eq_ignore_ascii_case(expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_vectors() {
        let values =
            |bytes| -> Vec<String> { (digests(bytes).into_iter()).map(|row| row.value).collect() };
        let abc = values(b"abc");
        assert_eq!(
            abc[0],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            abc[1],
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert_eq!(abc[2], "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(abc[3], "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(values(b"")[3], "d41d8cd98f00b204e9800998ecf8427e");
        assert_ne!(values(b"a\nb"), values(b"a\r\nb"));
    }

    #[test]
    fn an_expected_value_finds_its_row() {
        let rows = digests(b"abc");
        assert_eq!(
            matching(&rows, " 900150983CD24FB0D6963F7D28E17F72\n"),
            Some(3)
        );
        assert_eq!(matching(&rows, "900150983cd24fb0"), None);
        assert_eq!(matching(&rows, ""), None);
    }
}
