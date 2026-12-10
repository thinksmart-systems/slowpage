use proptest::prelude::*;
use spike_bold_word_starts::{bold_prefix_len, decorate, words, LetterRun};

fn is_combining_mark(ch: char) -> bool {
    matches!(ch, '\u{0300}'..='\u{036F}')
}

fn arb_latin_letter() -> impl Strategy<Value = char> {
    prop_oneof![
        4 => prop::char::range('a', 'z'),
        2 => prop::char::range('A', 'Z'),
        2 => prop::sample::select(vec![
            'á', 'é', 'í', 'ó', 'ú', 'ü', 'ñ', 'ç', 'ø', 'æ', 'œ', 'À', 'É', 'Ö', 'Ü', 'ß',
        ]),
    ]
}

fn arb_combining_mark() -> impl Strategy<Value = char> {
    prop::char::range('\u{0300}', '\u{036F}')
}

fn arb_latin_cluster() -> impl Strategy<Value = String> {
    (
        arb_latin_letter(),
        prop::collection::vec(arb_combining_mark(), 0..=2),
    )
        .prop_map(|(base, marks)| {
            let mut out = String::with_capacity(1 + marks.len());
            out.push(base);
            for mark in marks {
                out.push(mark);
            }
            out
        })
}

fn arb_latin_word(min_letters: usize, max_letters: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(arb_latin_cluster(), min_letters..=max_letters)
        .prop_map(|clusters| clusters.concat())
}

fn base_letter_count(s: &str) -> usize {
    s.chars().filter(|&ch| !is_combining_mark(ch)).count()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn long_words_never_overlap_claimed_fifth_ratios(word in arb_latin_word(7, 160)) {
        let run = LetterRun::parse(&word).expect("generated Latin word must parse");
        let prefix_chars = bold_prefix_len(run);
        let total_chars = word.chars().count();
        prop_assert!(prefix_chars >= 1 && prefix_chars <= total_chars);

        let prefix: String = word.chars().take(prefix_chars).collect();
        let rest: String = word.chars().skip(prefix_chars).collect();
        if let Some(next_ch) = rest.chars().next() {
            prop_assert!(
                !is_combining_mark(next_ch),
                "bold prefix must never split a combining mark from its base letter"
            );
        }

        let total_letters = base_letter_count(&word);
        let bold_letters = base_letter_count(&prefix);
        prop_assert!(total_letters >= 7);
        prop_assert_ne!(bold_letters * 5, total_letters * 2);
        prop_assert_ne!(bold_letters * 5, total_letters * 3);
    }

    #[test]
    fn short_words_bound_prefix_and_keep_combining_clusters_intact(word in arb_latin_word(1, 6)) {
        let run = LetterRun::parse(&word).expect("generated short Latin word must parse");
        let prefix_chars = bold_prefix_len(run);
        let total_chars = word.chars().count();
        prop_assert!(prefix_chars >= 1 && prefix_chars <= total_chars);

        let rest_first = word.chars().nth(prefix_chars);
        if let Some(next_ch) = rest_first {
            prop_assert!(
                !is_combining_mark(next_ch),
                "bold prefix must never split a combining mark from its base letter"
            );
        }
    }

    #[test]
    fn words_iterator_produces_sorted_non_overlapping_valid_runs(text in any::<String>()) {
        let mut prev_end: Option<usize> = None;
        for span in words(&text) {
            let start = span.at();
            let raw = span.run().as_str();
            let end = start + raw.len();
            prop_assert!(text.is_char_boundary(start));
            prop_assert!(text.is_char_boundary(end));
            prop_assert_eq!(&text[start..end], raw);
            if let Some(prev) = prev_end {
                prop_assert!(start > prev, "word spans must be strictly separated");
            }
            prev_end = Some(end);
            prop_assert_eq!(LetterRun::parse(raw), Some(span.run()));
            let prefix = bold_prefix_len(span.run());
            prop_assert!(prefix >= 1 && prefix <= raw.chars().count());
        }
    }

    #[test]
    fn decorate_never_panics_and_is_identity_when_disabled(
        text in "[^<>]{0,160}"
    ) {
        let html = format!("<html><body><p>{text}</p></body></html>");
        prop_assert_eq!(decorate(&html, false), html.clone());
        let decorated = decorate(&html, true);
        prop_assert!(decorated.contains("<p>"));
        prop_assert!(decorated.contains("</p>"));
    }
}
