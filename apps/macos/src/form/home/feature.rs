//! The reading place stays primary, including on navigation and image-only pages.
use super::*;
use nsh_core::element::ImageSrc;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub span: f32,
    pub left: f32,
    pub room: f32,
    pub short: bool,
    pub index: usize,
    pub count: usize,
}

impl Layout {
    fn number(self, folio: f32) -> impl IntoElement {
        view()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(if folio < 50. { 6. } else { 10. }))
            .flex_shrink(0.)
            .child(
                text(format!("{:02}", self.index + 1))
                    .font_family(SharedString::from("Helvetica Neue"))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(masthead::ORANGE).to_hsla())
                    .text_size(px(folio))
                    .line_height(px(folio * 1.1)),
            )
            .child(view().pb(px(folio * 0.1)).child(label(
                format!("/ {:02}", self.count),
                if folio < 50. { 12. } else { 13. },
                false,
            )))
    }

    pub(super) fn show(self, current: Resume<'_>, action: AnyElement) -> AnyElement {
        let Some(excerpt) = current.excerpt else {
            return self.book(current.book, action);
        };
        let book = current.book;
        let compact = self.left == 0.;
        let measure = self.span - self.left;
        let top = if self.short {
            24.
        } else {
            (self.room * if compact { 0.09 } else { 0.15 }).min(140.)
        };
        let bottom = if self.short {
            24.
        } else {
            (self.room * 0.10).min(90.)
        };
        let gap = if compact {
            if self.short {
                28.
            } else {
                40.
            }
        } else {
            20.
        };
        let folio = if compact {
            if self.short {
                38.
            } else {
                46.
            }
        } else {
            (self.span * 0.083).min(96.)
        };
        let mut details = view()
            .min_w(px(0.))
            .flex_shrink(1.)
            .flex()
            .flex_col()
            .gap(px(if self.short { 2. } else { 6. }))
            .child(label(
                book.title.clone(),
                if compact { 20. } else { 23. },
                true,
            ));
        let pct_label = book.percent.map(|p| format!("{p}%"));
        let reads_label = (book.read_count > 0).then(|| format!("已读 {} 遍", book.read_count));
        let byline = [
            book.author.as_str(),
            book.position.as_str(),
            pct_label.as_deref().unwrap_or(""),
            reads_label.as_deref().unwrap_or(""),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   ");
        if !byline.is_empty() {
            details = details.child(label(byline, if compact { 13. } else { 15. }, false));
        }
        if let Some(p) = book.percent.filter(|&p| p > 0) {
            let bar_w = if compact { 120.0_f32 } else { 156.0_f32 };
            details = details.child(
                view()
                    .mt(px(4.))
                    .w(px(bar_w))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(wash(0.10))
                    .child(
                        view()
                            .w(px(bar_w * f32::from(p.min(100)) / 100.))
                            .h(px(2.))
                            .rounded(px(1.))
                            .bg(rgb(masthead::ORANGE).to_hsla()),
                    ),
            );
        }
        let mut source = view().flex().flex_shrink(0.);
        if compact {
            source = source.w_full().flex_row().items_center().gap(px(24.));
        } else {
            source = source.w(px(self.left - gap)).flex_col().gap(px(14.));
            details = details.child(label(publication(book), 13., false));
        }
        let source = source.child(self.number(folio)).child(details);
        let available = self.room - top - bottom - 56. - if compact { gap + 54. } else { 0. };
        let prose = passage(book, excerpt, measure, available, compact);
        let article = view()
            .w(px(measure))
            .flex_1()
            .flex()
            .flex_col()
            .child(prose)
            .child(view().flex_1())
            .child(action);
        let body = view()
            .flex_1()
            .w_full()
            .flex()
            .pt(px(top))
            .pb(px(bottom))
            .gap(px(gap));
        let body = if compact {
            body.flex_col()
        } else {
            body.flex_row()
        };
        body.child(source).child(article).into_element()
    }

    fn book(self, book: &CoverCard, action: AnyElement) -> AnyElement {
        let compact = self.left == 0.;
        let gap = if compact { 24. } else { 40. };
        let column = if compact {
            self.span * 0.30 + gap
        } else {
            self.left
        };
        let width = self.span - column;
        let cover = (column - gap).min((self.room - 64.) / 1.5).min(300.);
        let height = (cover * 1.5).max(if self.short { 240. } else { 300. });
        let title_size = (width / 12.).clamp(25., if self.short { 34. } else { 52. });
        let mut info =
            view()
                .w(px(width))
                .flex()
                .flex_col()
                .gap(px(if self.short { 8. } else { 12. }));
        if self.count > 1 {
            info = info.child(self.number(if self.short { 24. } else { 32. }));
        }
        info = info.child(
            text(book.title.clone())
                .accessible(true)
                .label(book.title.clone())
                .font_family(SharedString::from(crate::tokens::FONT_STACK))
                .font_weight(crate::tokens::NAME_WEIGHT)
                .text_color(ink())
                .text_size(px(title_size))
                .line_height(px((title_size * 1.18).ceil()))
                .number_of_lines(3),
        );
        if !book.author.is_empty() {
            info = info.child(label(
                book.author.clone(),
                if compact { 15. } else { 18. },
                false,
            ));
        }
        let pct_label = book.percent.map(|p| format!("{p}%")).unwrap_or_default();
        let reads_label = if book.read_count > 0 {
            format!("已读 {} 遍", book.read_count)
        } else {
            String::new()
        };
        let location = [
            book.position.clone(),
            pct_label,
            reads_label,
            publication(book),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   ");
        info = info.child(label(location, 13., false));
        view()
            .flex_1()
            .flex()
            .flex_row()
            .items_center()
            .child(
                view()
                    .w(px(column))
                    .child(cover_art(book, cover, cover * 1.5)),
            )
            .child(
                view()
                    .flex()
                    .flex_col()
                    .h(px(height))
                    .justify_center()
                    .gap(px(if self.short { 24. } else { 40. }))
                    .child(info)
                    .child(action),
            )
            .into_element()
    }
}

fn publication(book: &CoverCard) -> String {
    let kind = if book.pdf { "PDF" } else { "EPUB" };
    [book.opened.as_str(), kind]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   ")
}

fn typeset_passage_image(
    copy: &str,
    measure: f32,
    font: f32,
    leading: f32,
    lines: u32,
    cjk: bool,
) -> Option<(ImageSrc, f32, f32)> {
    use std::sync::{Mutex, OnceLock};
    #[derive(PartialEq, Eq)]
    struct Key {
        copy: String,
        measure_q: i32,
        font_q: i32,
        leading_q: i32,
        lines: u32,
        cjk: bool,
    }
    static CACHE: OnceLock<Mutex<Option<(Key, ImageSrc, f32, f32)>>> = OnceLock::new();
    let key = Key {
        copy: copy.to_owned(),
        measure_q: measure.round() as i32,
        font_q: (font * 4.0).round() as i32,
        leading_q: (leading * 4.0).round() as i32,
        lines,
        cjk,
    };
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cell.lock() {
        if let Some((cached, src, w, h)) = guard.as_ref() {
            if *cached == key {
                return Some((src.clone(), *w, *h));
            }
        }
    }
    let setter = crate::typeset_page::shared_typesetter()?;
    let raster = setter.raster_excerpt(slowpage_typeset::ExcerptInput {
        text: copy,
        measure,
        font_size: font,
        leading,
        max_lines: lines,
        cjk,
        scale: 2.0,
    })?;
    let src = ImageSrc::rgba(raster.width, raster.height, raster.rgba);
    let w = raster.width_pt;
    let h = raster.height_pt;
    if let Ok(mut guard) = cell.lock() {
        *guard = Some((key, src.clone(), w, h));
    }
    Some((src, w, h))
}

fn passage(
    book: &CoverCard,
    excerpt: &str,
    measure: f32,
    available: f32,
    compact: bool,
) -> AnyElement {
    let (copy, cjk) = display_copy(without_heading_number(excerpt, book.pdf));
    let count = copy.chars().count();
    let lines = if cjk && count <= 30 { 3 } else { 4 };
    let columns = if cjk {
        (count.div_ceil(lines as usize) as f32 + 0.7).max(if compact { 13.5 } else { 10.55 })
    } else {
        (count as f32 * 0.14).max(14.)
    };
    let ratio = if cjk { 1.38 } else { 1.18 };
    let font = (measure / columns)
        .min(available / lines as f32 / ratio)
        .min(if compact {
            40.
        } else if cjk {
            68.
        } else {
            74.
        })
        .max(18.);
    let leading = (font * ratio).floor();
    if let Some((src, w, h)) = typeset_passage_image(copy, measure, font, leading, lines, cjk) {
        return view()
            .relative()
            .w(px(w))
            .h(px(h))
            .max_h(px(leading * lines as f32))
            .overflow_hidden()
            .child(image(src).w(px(w)).h(px(h)))
            .child(
                text(excerpt.to_owned())
                    .absolute()
                    .inset(px(0.))
                    .opacity(0.)
                    .pointer_events(PointerEvents::None)
                    .accessible(true)
                    .label(excerpt.to_owned())
                    .text_size(px(font))
                    .line_height(px(leading))
                    .number_of_lines(lines),
            )
            .into_element();
    }
    let cells = (measure / font).floor() as usize;
    let phrases = phrase_lines(copy, cells, lines as usize)
        .or_else(|| balanced_clauses(copy, cells, lines as usize));
    let width = if phrases.is_some() || !cjk {
        measure
    } else {
        measure_for_passage(copy, font, measure)
    };
    let prose = text(phrases.unwrap_or_else(|| copy.to_owned()))
        .accessible(true)
        .label(excerpt.to_owned())
        .w(px(width))
        .font_family(SharedString::from(if cjk {
            "Songti SC"
        } else {
            "Iowan Old Style"
        }))
        .font_weight(FontWeight::NORMAL)
        .text_color(ink())
        .text_size(px(font))
        .line_height(px(leading))
        .number_of_lines(lines);

    view()
        .max_h(px(leading * lines as f32))
        .overflow_hidden()
        .child(prose)
        .into_element()
}
