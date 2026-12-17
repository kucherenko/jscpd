// hash.rs

use xxhash_rust::xxh3::xxh3_64;

/// Fibonacci hashing constant for good bit distribution.
pub const HASH_BASE: u64 = 0x9e3779b97f4a7c15;

/// Compute a deterministic hash for a single token given its kind byte and value string.
/// Uses xxh3_64 XORed with kind cast to u64.
pub fn token_hash(kind: u8, value: &str) -> u64 {
    xxh3_64(value.as_bytes()) ^ (kind as u64)
}

/// Hash a token with optional case folding.
///
/// `ignore_case = false` is equivalent to `token_hash(kind.discriminant(), value)`.
#[inline]
pub fn hash_token(kind_discriminant: u8, value: &str, ignore_case: bool) -> u64 {
    if ignore_case {
        xxh3_64(value.to_lowercase().as_bytes()) ^ (kind_discriminant as u64)
    } else {
        xxh3_64(value.as_bytes()) ^ (kind_discriminant as u64)
    }
}

/// Hash a pair of duplicated snippets independent of fragment order, so the
/// same clone pair yields the same hash regardless of which copy the detector
/// labels as fragment A (file discovery order varies between runs).
///
/// Line endings are normalized (CR stripped) before hashing: fingerprints must
/// be identical for CRLF and LF checkouts of the same content, or committed
/// baselines break across platforms and --baseline-from-ref reports every
/// clone as new on Windows, where git's autocrlf gives the temporary base-ref
/// worktree CRLF content while the scanned tree has LF (or vice versa).
pub fn snippet_pair_hash(a: &str, b: &str) -> u64 {
    let a = strip_cr(a);
    let b = strip_cr(b);
    let (first, second) = if a <= b { (&a, &b) } else { (&b, &a) };
    let mut buf = Vec::with_capacity(first.len() + second.len() + 1);
    buf.extend_from_slice(first.as_bytes());
    buf.push(0); // separator: keeps ("ab","c") distinct from ("a","bc")
    buf.extend_from_slice(second.as_bytes());
    xxh3_64(&buf)
}

/// Hash a pair of token-hash sequences independent of fragment order.
///
/// Used for baseline and reporter clone fingerprints: building the identity
/// from the clone's own non-whitespace, non-comment tokens keeps fingerprints
/// stable under re-indentation, comments inside the clone, line-ending changes,
/// and edits on the first or last line outside the clone's own span.
pub fn token_pair_hash(a: &[u64], b: &[u64]) -> u64 {
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    let mut buf = Vec::with_capacity((first.len() + second.len() + 2) * 8);
    buf.extend_from_slice(&(first.len() as u64).to_le_bytes());
    for &h in first {
        buf.extend_from_slice(&h.to_le_bytes());
    }
    buf.extend_from_slice(&(second.len() as u64).to_le_bytes());
    for &h in second {
        buf.extend_from_slice(&h.to_le_bytes());
    }
    xxh3_64(&buf)
}

fn strip_cr(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('\r') {
        std::borrow::Cow::Owned(s.replace('\r', ""))
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Compute the initial polynomial hash of a window of token hashes.
/// hash = h[0]*BASE^(n-1) + h[1]*BASE^(n-2) + ... + h[n-1]*BASE^0
/// Uses wrapping arithmetic throughout.
pub fn hash_window(hashes: &[u64]) -> u64 {
    hashes
        .iter()
        .fold(0u64, |acc, &h| acc.wrapping_mul(HASH_BASE).wrapping_add(h))
}

/// Roll the hash one position: remove `outgoing` (the token leaving the window),
/// add `incoming` (the token entering the window).
///
/// `window_power` must be precomputed by the caller as `base_pow(window_size - 1)`
/// **once per format group** before the sliding-window loop — not on every call.
/// This eliminates an O(window_size) loop from the hot path.
///
/// If per-language min_tokens is introduced in future, recompute `window_power`
/// per `detect_in_group` invocation using that group's min_tokens value.
///
/// new_hash = (current - outgoing * window_power) * BASE + incoming
/// All arithmetic is wrapping.
pub fn roll(current: u64, outgoing: u64, incoming: u64, window_power: u64) -> u64 {
    current
        .wrapping_sub(outgoing.wrapping_mul(window_power))
        .wrapping_mul(HASH_BASE)
        .wrapping_add(incoming)
}

/// Compute HASH_BASE^n using wrapping multiplication.
/// Call once per format group to obtain the `window_power` argument for `roll()`.
pub fn base_pow(n: usize) -> u64 {
    let mut result = 1u64;
    for _ in 0..n {
        result = result.wrapping_mul(HASH_BASE);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_hash_is_deterministic() {
        let h1 = token_hash(1, "function");
        let h2 = token_hash(1, "function");
        assert_eq!(h1, h2);
    }

    #[test]
    fn token_hash_differs_by_kind() {
        let h1 = token_hash(1, "x");
        let h2 = token_hash(2, "x");
        assert_ne!(h1, h2);
    }

    #[test]
    fn snippet_pair_hash_is_order_insensitive() {
        let h1 = snippet_pair_hash("fn a() {}", "fn b() {}");
        let h2 = snippet_pair_hash("fn b() {}", "fn a() {}");
        assert_eq!(h1, h2, "swapping fragments must not change the hash");
    }

    #[test]
    fn snippet_pair_hash_is_line_ending_agnostic() {
        let lf = snippet_pair_hash("fn a() {\n}\n", "fn b() {\n}\n");
        let crlf = snippet_pair_hash("fn a() {\r\n}\r\n", "fn b() {\r\n}\r\n");
        let mixed = snippet_pair_hash("fn a() {\r\n}\r\n", "fn b() {\n}\n");
        assert_eq!(lf, crlf, "CRLF and LF content must fingerprint identically");
        assert_eq!(lf, mixed, "mixed line endings must fingerprint identically");
    }

    #[test]
    fn snippet_pair_hash_separator_prevents_boundary_collisions() {
        let h1 = snippet_pair_hash("ab", "c");
        let h2 = snippet_pair_hash("a", "bc");
        assert_ne!(h1, h2, "concatenation boundary must be unambiguous");
    }

    #[test]
    fn token_pair_hash_is_order_insensitive() {
        let a = [10u64, 20, 30];
        let b = [10u64, 25, 30];
        assert_eq!(
            token_pair_hash(&a, &b),
            token_pair_hash(&b, &a),
            "swapping fragments must not change the token pair hash"
        );
    }

    #[test]
    fn token_pair_hash_length_prefix_prevents_boundary_collisions() {
        let h1 = token_pair_hash(&[1, 2], &[3]);
        let h2 = token_pair_hash(&[1], &[2, 3]);
        assert_ne!(h1, h2, "token sequence boundary must be unambiguous");
    }

    #[test]
    fn hash_window_single_element() {
        let h = token_hash(0, "a");
        // Window of 1: fold with initial 0 → 0 * BASE + h = h
        assert_eq!(hash_window(&[h]), h);
    }

    #[test]
    fn roll_matches_naive_recompute() {
        let a = token_hash(0, "a");
        let b = token_hash(0, "b");
        let c = token_hash(0, "c");
        let d = token_hash(0, "d");

        let initial = hash_window(&[a, b, c]);
        let wp = base_pow(3 - 1);
        let rolled = roll(initial, a, d, wp);
        let naive = hash_window(&[b, c, d]);
        assert_eq!(rolled, naive, "rolled hash must match naive recomputation");
    }

    #[test]
    fn roll_window_of_one() {
        let a = token_hash(0, "hello");
        let b = token_hash(0, "world");
        let initial = hash_window(&[a]);
        let wp = base_pow(1 - 1); // BASE^0 = 1
        let rolled = roll(initial, a, b, wp);
        let naive = hash_window(&[b]);
        assert_eq!(rolled, naive);
    }

    #[test]
    fn hash_window_empty_is_zero() {
        assert_eq!(hash_window(&[]), 0u64);
    }

    #[test]
    fn hash_token_case_insensitive_matches_different_case() {
        let h1 = hash_token(1, "Function", true);
        let h2 = hash_token(1, "function", true);
        assert_eq!(h1, h2, "ignore_case=true must fold case before hashing");
    }

    #[test]
    fn hash_token_case_sensitive_differs() {
        let h1 = hash_token(1, "Function", false);
        let h2 = hash_token(1, "function", false);
        assert_ne!(h1, h2, "ignore_case=false must not fold case");
    }

    #[test]
    fn hash_token_no_ignore_case_matches_token_hash() {
        let h1 = hash_token(2, "hello", false);
        let h2 = token_hash(2, "hello");
        assert_eq!(
            h1, h2,
            "hash_token(ignore_case=false) must match token_hash"
        );
    }
}
