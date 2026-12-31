//! The kinds of problems a scan can be limited to and the list filtered by (ADR 0150).

use serde::{Deserialize, Serialize};

use super::{Detail, Scanner};

/// Every finding has exactly one. In a list of them, no category stands for all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Injection,
    Xss,
    Files,
    Ssrf,
    Deserialization,
    Crypto,
    Auth,
    WebConfig,
    Dependencies,
    Secrets,
    Other,
}

impl Category {
    pub const ALL: [Self; 11] = [
        Self::Injection,
        Self::Xss,
        Self::Files,
        Self::Ssrf,
        Self::Deserialization,
        Self::Crypto,
        Self::Auth,
        Self::WebConfig,
        Self::Dependencies,
        Self::Secrets,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Injection => "Injection",
            Self::Xss => "XSS",
            Self::Files => "Files & paths",
            Self::Ssrf => "SSRF & redirect",
            Self::Deserialization => "XML & deserialization",
            Self::Crypto => "Crypto & TLS",
            Self::Auth => "Auth & session",
            Self::WebConfig => "Web config",
            Self::Dependencies => "Dependencies",
            Self::Secrets => "Secrets",
            Self::Other => "Other",
        }
    }

    /// The scanner that finds these.
    pub fn scanner(self) -> Scanner {
        match self {
            Self::Dependencies => Scanner::OsvScanner,
            Self::Secrets => Scanner::Gitleaks,
            _ => Scanner::Opengrep,
        }
    }

    pub fn of(detail: &Detail) -> Self {
        match detail {
            Detail::Source { cwe, .. } => Self::of_cwe(*cwe),
            Detail::Secret { .. } => Self::Secrets,
            Detail::Dependency { .. } => Self::Dependencies,
        }
    }

    /// The category of a problem in the source.
    pub fn of_cwe(cwe: Option<u32>) -> Self {
        match cwe {
            Some(
                74 | 77 | 78 | 88 | 89 | 90 | 93 | 94 | 95 | 134 | 155 | 564 | 643 | 706 | 917
                | 943 | 1336,
            ) => Self::Injection,
            Some(79 | 80 | 83 | 87 | 116) => Self::Xss,
            Some(22 | 23 | 36 | 59 | 73 | 276 | 277 | 377 | 378 | 379 | 409 | 434 | 552 | 732) => {
                Self::Files
            }
            Some(601 | 918 | 939) => Self::Ssrf,
            Some(91 | 112 | 502 | 611 | 776 | 827) => Self::Deserialization,
            Some(
                208
                | 295
                | 297
                | 310
                | 311
                | 312
                | 319
                | 322
                | 325..=331
                | 338
                | 347
                | 353
                | 354
                | 696
                | 757
                | 759
                | 760
                | 780
                | 916,
            ) => Self::Crypto,
            Some(
                259 | 269 | 284 | 285 | 287 | 305 | 306 | 307 | 321 | 352 | 384 | 521 | 522 | 539
                | 613 | 614 | 620 | 639 | 640 | 798 | 862 | 863 | 1004 | 1275 | 1390,
            ) => Self::Auth,
            // 272 and 1321 are the Electron switches that open Node to a web page.
            Some(16 | 113 | 272 | 346 | 348 | 358 | 489 | 644 | 693 | 942 | 1021 | 1321 | 1327) => {
                Self::WebConfig
            }
            _ => Self::Other,
        }
    }

    /// Whether a scan or a filter with `chosen` covers this one.
    pub fn is_in(self, chosen: &[Self]) -> bool {
        chosen.is_empty() || chosen.contains(&self)
    }

    /// Sorted, each once; all of them become the empty list.
    pub fn normal(mut chosen: Vec<Self>) -> Vec<Self> {
        chosen.sort_unstable();
        chosen.dedup();
        if chosen.len() == Self::ALL.len() {
            chosen.clear();
        }
        chosen
    }
}

impl Scanner {
    pub const ALL: [Self; 3] = [Self::Opengrep, Self::OsvScanner, Self::Gitleaks];

    /// Whether a scan of `chosen` needs this scanner.
    pub fn is_for(self, chosen: &[Category]) -> bool {
        chosen.is_empty() || chosen.iter().any(|c| c.scanner() == self)
    }
}
