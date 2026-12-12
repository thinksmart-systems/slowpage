/// The book is on screen. The library is not.
pub fn reader_shown(book_open: bool, on_library: bool) -> bool {
    book_open && !on_library
}

/// An open PDF has no web view. The reading clock still uses that book.
pub fn reading_clock_open(web: bool, pdf: bool) -> bool {
    web || pdf
}

/// The glyph-run page is a reader too. The clock stays on while it is showing.
pub fn reading_surface_open(web: bool, pdf: bool, typeset: bool) -> bool {
    reading_clock_open(web, pdf) || typeset
}

/// The first status for a shell book. The open-time title is the other path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadingChrome {
    pub title_opacity: f32,
    pub chrome_shared: bool,
}

pub fn enter_reading_chrome(
    shell: bool,
    reading: bool,
    lights: f32,
    opened_title: f32,
) -> ReadingChrome {
    if shell && reading {
        ReadingChrome {
            title_opacity: lights,
            chrome_shared: true,
        }
    } else {
        ReadingChrome {
            title_opacity: opened_title,
            chrome_shared: false,
        }
    }
}
