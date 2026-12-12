//! Optional dust jackets. No file paths, book text, or metadata leave the
//! process. The original cover and its cache are never modified.
use super::*;
use nsh_core::element::ImageSrc;

const PAPER: [u32; 8] = [
    0xefe0b8, 0xd9cee7, 0xb4d2e6, 0xb7c6a3, 0xefbc91, 0xdfdcd1, 0xc4ceea, 0xeeb99f,
];

fn edition(card: &CoverCard) -> (usize, usize) {
    // Stable across restarts, path changes, sorting and search.
    let hash = card
        .title
        .bytes()
        .chain([0])
        .chain(card.author.bytes())
        .fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        });
    // Use independent bits for the paper and print, including for PDFs.
    ((hash as usize) % PAPER.len(), (hash >> 29) as usize)
}

fn motif(index: usize) -> Option<ImageSrc> {
    // Eight bounded, reusable raster keys for the whole collection.
    thread_local! {static ART:[Option<ImageSrc>;8]=std::array::from_fn(render);}
    ART.with(|art| art.get(index).cloned().flatten())
}

fn render(index: usize) -> Option<ImageSrc> {
    let mut body = String::new();
    let sun = r##"<circle fill="#ff4d00" cx="212" cy="85" r="76"/>"##;
    match index {
        0 => {
            body.push_str(sun);
            for (x, y, scale) in [(80, 86, 1.), (226, 161, 0.72), (24, 187, 0.42)] {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="4" d="M128 238 Q125 160 {x} {y}"/><g transform="translate({x} {y}) scale({scale})">"#
                );
                for i in 0..18 {
                    body += &format!(
                        r#"<ellipse cy="-46" ry="48" rx="15" transform="rotate({})"/>"#,
                        i * 20
                    );
                }
                body += "</g>";
            }
        }
        1 => {
            body += r##"<circle cx="100" cy="112" r="89"/><circle cx="200" cy="112" r="89" fill="#eb4d21"/><path fill="#fffbf1" d="M150 38a89 89 0 0 1 0 148 89 89 0 0 1 0-148"/>"##
        }
        4 => {
            for i in 0..9 {
                for j in 0..8 {
                    let radius = (i * j + 4) % 13;
                    if radius == 0 {
                        continue;
                    }
                    body += &format!(
                        r#"<circle cx="{}" cy="{}" r="{}"/>"#,
                        30 + 30 * i,
                        18 + j * 27,
                        radius
                    );
                }
            }
        }
        3 => {
            for i in 0..12 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="8" d="M-8 {}l90 -80 75 45 69 -45 85 80"/>"#,
                    90 + 12 * i
                );
            }
        }
        2 => {
            for i in 0..7 {
                let x = i * 45 - 16;
                body += &format!(
                    r##"<path fill="{}" d="M{x} 220v-140l40 -60v140Z"/>"##,
                    if i == 4 { "#ff4d00" } else { "#141413" }
                );
            }
        }
        6 => {
            body += sun;
            for i in 0..19 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="6" d="M{} 240 Q120 0 322 {}"/>"#,
                    12 * i - 64,
                    8 * i + 24
                );
            }
        }
        7 => {
            for i in 0..8 {
                body += &format!(
                    r##"<circle cx="{}" cy="120" r="{}" fill="none" stroke="{}" stroke-width="10"/>"##,
                    114 + i * 6,
                    16 + i * 17,
                    if i == 2 { "#ff4d00" } else { "#141413" }
                );
            }
        }
        _ => {
            body += sun;
            for i in 0..10 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="7" d="M-5 {}q78 -95 150 -15t170 0"/>"#,
                    96 + i * 12
                );
            }
        }
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="240" fill="#141413">{body}</svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
    let mut p = resvg::tiny_skia::Pixmap::new(600, 480)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(2., 2.),
        &mut p.as_mut(),
    );
    Some(ImageSrc::rgba(600, 480, p.take()))
}

pub(super) fn jacket(card: &CoverCard, w: f32, h: f32) -> AnyElement {
    let (color, art) = edition(card);
    let title_size =
        (w * 0.125).min((w * 1.72 / text_width(&card.title, 1.).max(1.)).max(w * 0.071));
    let mut field = view()
        .w(px(w))
        .h(px(h))
        .bg(rgb(PAPER[color]).to_hsla())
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
                .text_color(ink()),
        )
        .child(
            view().mt(px(w * 0.055)).child(
                text(card.title.clone())
                    .font_family(SharedString::from(if card.title.is_ascii() {
                        "Baskerville"
                    } else {
                        "Songti SC"
                    }))
                    .text_size(px(title_size))
                    .line_height(px(title_size * 1.12))
                    .font_weight(FontWeight::BOLD)
                    .text_color(ink())
                    .number_of_lines(2),
            ),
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
                        .text_color(ink())
                        .truncate(),
                ),
        );
    if let Some(src) = motif(art) {
        field = field.child(
            image(src)
                .absolute()
                .top(px(w * 0.46))
                .left(px(0.))
                .w(px(w))
                .h(px(w * 0.8)),
        );
    }
    field.into_element()
}

#[test]
fn all_jacket_prints_render() {
    for i in 0..8 {
        assert!(motif(i).is_some());
    }
}
