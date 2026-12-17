pub fn footer_zh(page: u32, pages: u32) -> (String, String) {
    let pages = pages.max(1);
    let page = page.clamp(1, pages);
    let left = pages.saturating_sub(page);
    (format!("{page}/{pages}页"), format!("本章还剩{left}页"))
}

pub fn product_page_footer(page: u32, pages: u32) -> (String, String) {
    if pages == 0 {
        return (String::new(), String::new());
    }
    footer_zh(page, pages)
}

/// The page row `publish` emits. The installed app uses the Chinese footer.
/// The dev spike keeps the English row.
pub fn shown_page_footer(product: bool, current: u32, pages: u32) -> (String, String) {
    if product {
        product_page_footer(current, pages)
    } else {
        let left = pages.saturating_sub(current);
        (format!("{current}/{pages}"), format!("{left} pages left"))
    }
}

#[test]
fn chinese_footer_matches_the_books_line() {
    let (left, right) = footer_zh(590, 1146);
    assert_eq!(left, "590/1146页");
    assert_eq!(right, "本章还剩556页");
    let (left, right) = product_page_footer(2, 5);
    assert_eq!(left, "2/5页");
    assert_eq!(right, "本章还剩3页");
    assert_eq!(product_page_footer(1, 0), (String::new(), String::new()));
    let (left, right) = footer_zh(2, 2);
    assert_eq!(left, "2/2页");
    assert_eq!(right, "本章还剩0页");
}

/// WebKit measures only the loaded spine item. Never present those
/// counts as a book total when more than one document is involved.
pub fn web_footer(native: bool, documents: usize, page: u32, pages: u32) -> (String, String) {
    if !native || documents == 1 {
        return footer_zh(page, pages);
    }
    let remaining = pages.saturating_sub(page);
    let caption = if remaining == 0 {
        "本章结束".to_owned()
    } else {
        format!("本章还剩 {remaining} 页")
    };
    (caption, String::new())
}

#[test]
fn web_chapter_counts_are_never_book_totals_in_the_shell() {
    assert_eq!(
        web_footer(true, 31, 1, 3),
        ("本章还剩 2 页".into(), String::new())
    );
    assert_eq!(web_footer(true, 31, 3, 3).0, "本章结束");
    assert_eq!(web_footer(true, 1, 1, 3).0, "1/3页");
    assert_eq!(web_footer(false, 31, 1, 3), footer_zh(1, 3));
}
