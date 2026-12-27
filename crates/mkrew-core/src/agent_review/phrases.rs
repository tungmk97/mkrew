//! Prompts that ask for another review or for a clearer answer, in Vietnamese and English.

use std::sync::LazyLock;

use regex::Regex;

/// A longer prompt is a brief that mentions a review, not a request for one.
const ASK_MAX: usize = 400;

/// The prompt asks for a review.
pub fn asks_review(prompt: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:re-?review|review|double[- ]check|(?:kiểm tra|check|rà|rà soát|soát) lại)\b",
        )
        .ok()
    });
    short(prompt) && RE.as_ref().is_some_and(|re| re.is_match(prompt))
}

/// The prompt asks to explain again, or more simply or briefly.
pub fn asks_clearer(prompt: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:(?:chưa|không|ko|k) hiểu|giải thích (?:lại|rõ|kỹ|đơn giản|dễ hiểu|cho dễ)|(?:cho|nói|viết) dễ hiểu|dễ hiểu hơn|ngắn gọn (?:lại|hơn|thôi)|(?:nói|trả lời|viết lại) ngắn gọn|(?:đơn giản|gọn|rõ) hơn|explain (?:it )?(?:again|simply|more simply)|(?:don't|do not|didn't) understand|(?:simple|plain) (?:terms|words|english)|eli5)\b",
        )
        .ok()
    });
    short(prompt) && RE.as_ref().is_some_and(|re| re.is_match(prompt))
}

/// Short, and not a slash command.
fn short(prompt: &str) -> bool {
    !prompt.starts_with('/') && prompt.chars().count() < ASK_MAX
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_requests() {
        for prompt in [
            "review lại giúp tôi",
            "Re-review please",
            "kiểm tra lại xem",
        ] {
            assert!(asks_review(prompt), "{prompt}");
        }
        for prompt in [
            "preview the page",
            "/skill:requesting-code-review",
            "fix it",
        ] {
            assert!(!asks_review(prompt), "{prompt}");
        }
        assert!(!asks_review(&format!("review {}", "a".repeat(400))));
    }

    #[test]
    fn requests_for_a_clearer_answer() {
        for prompt in [
            "tôi chưa hiểu",
            "Viết ngắn gọn lại",
            "giải thích lại đi",
            "nói dễ hiểu hơn",
            "explain it simply",
            "I don't understand",
        ] {
            assert!(asks_clearer(prompt), "{prompt}");
        }
        for prompt in [
            "ok",
            "I understand",
            "explain the plan",
            "giải thích hàm này làm gì",
            "viết commit message ngắn gọn",
        ] {
            assert!(!asks_clearer(prompt), "{prompt}");
        }
    }
}
