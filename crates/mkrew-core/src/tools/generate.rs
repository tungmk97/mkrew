//! New ids and secrets. The caller brings the random bytes.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    UuidV4,
    UuidV7,
    Ulid,
    Secret,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFormat {
    Hex,
    Base64Url,
    /// Letters and digits; the length counts characters.
    Alphanumeric,
}

pub const MAX_COUNT: usize = 100;
pub const SECRET_LENGTH: std::ops::RangeInclusive<usize> = 8..=128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    pub kind: Kind,
    pub count: usize,
    /// Bytes of a secret, or its characters.
    pub length: usize,
    pub format: SecretFormat,
}

const ALPHANUMERIC: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// `ask.count` new values; `fill` writes random bytes over the whole slice.
pub fn generate(ask: &Ask, now_ms: u64, fill: &mut dyn FnMut(&mut [u8])) -> Vec<String> {
    (0..ask.count.clamp(1, MAX_COUNT))
        .map(|_| match ask.kind {
            Kind::UuidV4 => {
                let mut random = [0; 16];
                fill(&mut random);
                uuid::Builder::from_random_bytes(random)
                    .into_uuid()
                    .to_string()
            }
            Kind::UuidV7 => {
                let mut random = [0; 10];
                fill(&mut random);
                uuid::Builder::from_unix_timestamp_millis(now_ms, &random)
                    .into_uuid()
                    .to_string()
            }
            Kind::Ulid => {
                let mut random = [0; 16];
                fill(&mut random);
                ulid::Ulid::from_parts(now_ms, u128::from_be_bytes(random)).to_string()
            }
            Kind::Secret => secret(ask, fill),
        })
        .collect()
}

fn secret(ask: &Ask, fill: &mut dyn FnMut(&mut [u8])) -> String {
    let length = (ask.length).clamp(*SECRET_LENGTH.start(), *SECRET_LENGTH.end());
    let mut random = vec![0; length];
    match ask.format {
        SecretFormat::Hex => {
            fill(&mut random);
            random.iter().fold(String::new(), |mut out, byte| {
                // Writing to a `String` cannot fail.
                let _ = write!(out, "{byte:02x}");
                out
            })
        }
        SecretFormat::Base64Url => {
            fill(&mut random);
            URL_SAFE_NO_PAD.encode(&random)
        }
        SecretFormat::Alphanumeric => {
            let mut out = String::with_capacity(length);
            while out.len() < length {
                fill(&mut random);
                // 248 = 4 * 62: bytes from there on would make some characters more likely.
                let picked = (random.iter()).filter(|byte| **byte < 248);
                for byte in picked.take(length - out.len()) {
                    out.push(char::from(ALPHANUMERIC[usize::from(*byte) % 62]));
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASK: Ask = Ask {
        kind: Kind::UuidV4,
        count: 1,
        length: 8,
        format: SecretFormat::Hex,
    };

    /// Bytes 0, 1, 2, … and on.
    fn made(ask: Ask) -> Vec<String> {
        let mut next = 0u8;
        generate(&ask, 1_700_000_000_000, &mut |bytes| {
            for byte in bytes {
                *byte = next;
                next = next.wrapping_add(1);
            }
        })
    }

    #[test]
    fn ids_have_their_version_and_time() {
        assert_eq!(made(ASK), ["00010203-0405-4607-8809-0a0b0c0d0e0f"]);
        let v7 = made(Ask {
            kind: Kind::UuidV7,
            ..ASK
        });
        assert!(v7[0].starts_with("018bcfe5-6800-7"), "{}", v7[0]);
        let ulid = made(Ask {
            kind: Kind::Ulid,
            ..ASK
        });
        let ulid = ulid::Ulid::from_string(&ulid[0]).unwrap();
        assert_eq!(ulid.timestamp_ms(), 1_700_000_000_000);
    }

    #[test]
    fn the_count_and_the_length_stay_in_their_limits() {
        let many = made(Ask { count: 3, ..ASK });
        assert_eq!(many.len(), 3);
        assert_ne!(many[0], many[1]);
        assert_eq!(made(Ask { count: 0, ..ASK }).len(), 1);
        assert_eq!(made(Ask { count: 999, ..ASK }).len(), MAX_COUNT);
        let secret = |length, format| {
            made(Ask {
                kind: Kind::Secret,
                length,
                format,
                ..ASK
            })
            .remove(0)
        };
        assert_eq!(secret(8, SecretFormat::Hex), "0001020304050607");
        assert_eq!(secret(1, SecretFormat::Hex).len(), 16);
        assert_eq!(secret(999, SecretFormat::Hex).len(), 256);
        assert_eq!(secret(8, SecretFormat::Base64Url), "AAECAwQFBgc");
        assert_eq!(secret(8, SecretFormat::Alphanumeric), "ABCDEFGH");
    }

    #[test]
    fn letters_and_digits_are_equally_likely() {
        // Every byte value once: each character comes up four times.
        let mut calls = 0;
        let ask = Ask {
            kind: Kind::Secret,
            length: 128,
            format: SecretFormat::Alphanumeric,
            ..ASK
        };
        let mut next = 0u8;
        let both: String = (0..2)
            .flat_map(|_| {
                generate(&ask, 0, &mut |bytes| {
                    calls += 1;
                    for byte in bytes {
                        *byte = next;
                        next = next.wrapping_add(1);
                    }
                })
            })
            .collect();
        assert_eq!(both.len(), 256);
        // The second secret had eight bytes to drop, so it asked once more.
        assert_eq!(calls, 3);
        assert!(both.bytes().all(|b| ALPHANUMERIC.contains(&b)));
    }
}
