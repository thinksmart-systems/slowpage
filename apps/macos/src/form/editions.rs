//! Optional dust jackets. No file paths, book text, or metadata leave the
//! process. The original cover and its cache are never modified.
use super::*;
use nsh_core::element::ImageSrc;

mod prints;

const PAPER: [u32; 12] = [
    0xf6e9ce, 0xf3cdc3, 0xb9d7e8, 0xc1cfaa, 0xffc478, 0xe7e1d3, 0xc8d1ee, 0xf4bc97, 0xdaccea,
    0xeed775, 0xadd7ca, 0xead6b0,
];
const NIGHT: [u32; 6] = [0x142447, 0x293d32, 0x343032, 0x1e3851, 0x333059, 0x4b2737];
const FAMILIES: usize = 16;
const INKS: [(&str, &str); 4] = [
    ("#141413", "#ff4d00"),
    ("#17306c", "#e93d20"),
    ("#143b35", "#c83220"),
    ("#fff2d6", "#ff6335"),
];

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
struct Edition {
    paper: u32,
    print: usize,
    image_first: bool,
}

fn edition(title: &str, author: &str) -> Edition {
    // All decisions depend on bibliographic data only. Mix high and low
    // bits so volumes differing by a single digit get distinct designs.
    let mut hash = title
        .bytes()
        .chain([0])
        .chain(author.bytes())
        .fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        });
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb352d);
    hash ^= hash >> 15;
    let seed = hash as usize;
    let ink = (seed >> 8) % INKS.len();
    let paper = if ink == 3 { &NIGHT[..] } else { &PAPER[..] };
    Edition {
        paper: paper[(seed >> 12) % paper.len()],
        print: ink * FAMILIES + seed % FAMILIES,
        image_first: seed & (1 << 20) != 0,
    }
}

fn motif(index: usize) -> Option<ImageSrc> {
    // Render on first use. Sixty-four prints max, shared across every shelf
    // and book, even if a collection contains thousands of titles.
    use std::cell::OnceCell;
    thread_local! { static ART: [OnceCell<Option<ImageSrc>>; FAMILIES*INKS.len()] = std::array::from_fn(|_|OnceCell::new()); }
    ART.with(|art| art[index].get_or_init(|| render(index)).clone())
}

fn render(index: usize) -> Option<ImageSrc> {
    let (ink, accent) = INKS[index / FAMILIES];
    let mut body = prints::artwork(index % FAMILIES)
        .replace("black", ink)
        .replace("#141413", ink)
        .replace("#ff4d00", accent)
        .replace("#eb4d21", accent);
    if index / FAMILIES == 3 {
        body = body.replace("#fffbf1", "#17181a");
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="240" fill="{ink}">{body}</svg>"#
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
    let mut p = resvg::tiny_skia::Pixmap::new(360, 288)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(1.2, 1.2),
        &mut p.as_mut(),
    );
    Some(ImageSrc::rgba(360, 288, p.take()))
}

// Budget space for the longest unbreakable word as well as total length.
// Leave CJK line breaking to the native text engine.
fn title_style(title: &str, width: f32) -> (f32, u32) {
    let longest = title
        .split_whitespace()
        .filter(|w| w.is_ascii())
        .map(|w| text_width(w, 1.))
        .fold(1_f32, f32::max);
    let total = text_width(title, 1.);
    let lines = if total > 18. { 3 } else { 2 };
    let measure = (total / lines as f32).max(longest);
    let cap = if lines == 3 { 0.079 } else { 0.125 };
    (width * (0.82 / measure).clamp(0.071, cap), lines)
}

pub(super) fn jacket(
    card: &CoverCard,
    w: f32,
    h: f32,
    marquee: Option<gallery::Title>,
) -> AnyElement {
    let design = edition(&card.title, &card.author);
    let text_ink = rgb(if design.print / FAMILIES == 3 {
        0xfff6e8
    } else {
        0x151514
    })
    .to_hsla();
    let (title_size, lines) = title_style(&card.title, w);
    let mut field = view()
        .w(px(w))
        .h(px(h))
        .bg(rgb(design.paper).to_hsla())
        .flex()
        .flex_col()
        .px(px(w * 0.07))
        .pt(px(w * 0.06))
        .child(
            text("slowpage editions")
                .accessible(true)
                .label("slowpage editions")
                .text_size(px(w * 0.049))
                .font_weight(FontWeight::BOLD)
                .text_color(text_ink),
        )
        .child(
            view()
                .absolute()
                .left(px(w * 0.07))
                .w(px(w * 0.86))
                .top(px(w * if design.image_first { 1.01 } else { 0.166 }))
                .child({
                    let family = if card.title.is_ascii() {
                        "Baskerville"
                    } else {
                        "Songti SC"
                    };
                    let title = text(card.title.clone())
                        .font_family(SharedString::from(family))
                        .text_size(px(title_size))
                        .line_height(px(title_size * 1.12))
                        .font_weight(FontWeight::BOLD)
                        .text_color(text_ink)
                        .number_of_lines(lines)
                        .into_element();
                    if let Some(m) = marquee {
                        m.styled(
                            &card.title,
                            title_size,
                            FontWeight::BOLD,
                            title,
                            family,
                            text_ink,
                            title_size * 1.12,
                        )
                    } else {
                        title
                    }
                }),
        )
        .child(
            view()
                .absolute()
                .left(px(w * 0.07))
                .bottom(px(w * 0.075))
                .w(px(w * 0.86))
                .child(
                    text(card.author.clone())
                        .text_size(px((w * 0.056).max(9.)))
                        .text_color(text_ink)
                        .truncate(),
                ),
        );
    if let Some(src) = motif(design.print) {
        field = field.child(
            image(src)
                .absolute()
                .top(px(w * if design.image_first { 0.16 } else { 0.46 }))
                .left(px(0.))
                .w(px(w))
                .h(px(w * 0.8)),
        );
    }
    field.into_element()
}

#[test]
fn all_jacket_prints_render() {
    for i in 0..FAMILIES * INKS.len() {
        assert!(motif(i).is_some());
    }
}

#[test]
fn series_with_related_titles_have_varied_reproducible_jackets() {
    use std::collections::HashSet;
    let titles: Vec<_> = (1..=120)
        .map(|i| format!("Collected Stories {i}"))
        .collect();
    let mut designs: Vec<_> = titles.iter().map(|t| edition(t, "A. Bell")).collect();
    assert!(designs.iter().collect::<HashSet<_>>().len() >= 100);
    assert_eq!(
        designs
            .iter()
            .map(|d| d.print % FAMILIES)
            .collect::<HashSet<_>>()
            .len(),
        FAMILIES
    );
    designs.reverse();
    for (title, expected) in titles.iter().rev().zip(designs) {
        assert_eq!(edition(title, "A. Bell"), expected);
    }
}

#[test]
fn keep_a_long_word_intact_and_use_a_third_line_for_subtitles() {
    let w = 160.;
    let word = "Metamorphosis";
    assert!(text_width(word, title_style(word, w).0) < w * 0.86);
    let (size, lines) = title_style("Walden, and On The Duty Of Civil Disobedience", w);
    assert_eq!(lines, 3);
    assert!(size * 1.12 * (lines as f32) < 0.29 * w);
}
