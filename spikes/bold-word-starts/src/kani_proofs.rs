//! Kani symbolic verification harnesses for Bold Word Starts tier rules.
//!
//! Proves FR3052587B1 non-overlap and structural bounds across the full
//! non-overflowing symbolic length domain (`len >= 7`).

use super::tier_len;

/// Maximum length `n` for which `n * 45` cannot overflow `usize`.
const MAX_SAFE_LEN: usize = usize::MAX / 45;

#[kani::proof]
fn prove_tier_len_fr3052587b1_non_overlap() {
    let len: usize = kani::any();
    kani::assume((7..=MAX_SAFE_LEN).contains(&len));

    let count = tier_len(len);

    // Must never equal the 2/5 or 3/5 ratios claimed by FR3052587B1.
    assert_ne!(count * 5, len * 2);
    assert_ne!(count * 5, len * 3);
    assert!(count * 5 > len * 2);
    assert!(count * 5 < len * 3);
}

#[kani::proof]
fn prove_tier_len_strict_bounds() {
    let len: usize = kani::any();
    kani::assume((7..=MAX_SAFE_LEN).contains(&len));

    let count = tier_len(len);

    assert!(count >= 1);
    assert!(count < len);
}

#[kani::proof]
fn prove_tier_len_monotonic() {
    let len: usize = kani::any();
    kani::assume((7..=(MAX_SAFE_LEN - 1)).contains(&len));

    assert!(tier_len(len) <= tier_len(len + 1));
}
