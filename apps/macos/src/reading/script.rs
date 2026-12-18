use super::{clean_lang, face, fallback_css, page_css, PAPER, SLIDE_MS};

pub fn justify_source(enabled: bool) -> String {
    include_str!("../../../../spikes/justify/justify.js")
        .replace(
            "__TEX_LAYOUT__",
            include_str!("../../../../spikes/justify/vendor/tex-linebreak/layout.js"),
        )
        .replace(
            "__PATTERNS_US__",
            include_str!("../../../../spikes/justify/vendor/hyphenated-en-us/patterns.json"),
        )
        .replace(
            "__PATTERNS_GB__",
            include_str!("../../../../spikes/justify/vendor/hyphenated-en-gb/patterns.json"),
        )
        .replace("__JUSTIFY_ON__", if enabled { "true" } else { "false" })
        .replace("__BREAK_ALGO__", crate::breaks::BREAK_ALGO)
}

pub fn page_script(lang: &str) -> String {
    web_page_script(lang, crate::chrome::shell_on())
}

pub(super) fn web_page_script(lang: &str, native_footer: bool) -> String {
    let lang = clean_lang(lang);
    let fallback =
        serde_json::to_string(&fallback_css(&lang)).unwrap_or_else(|_| "\"\"".to_string());
    let page = serde_json::to_string(&page_css(&lang)).unwrap_or_else(|_| "\"\"".to_string());
    let face = face(&lang);
    SCRIPT
        .replace("__LANG__", &lang)
        .replace("__FALLBACK__", &fallback)
        .replace("__PAGE__", &page)
        .replace("__MS__", &SLIDE_MS.to_string())
        .replace("__EDGE__", &crate::visit::PAGE_EDGE.to_string())
        .replace("__SLOP__", &crate::visit::CLICK_SLOP.to_string())
        .replace("__PAPER__", PAPER)
        .replace("__TOP__", &face.margin_top.to_string())
        .replace("__NATIVE_FOOTER__", &native_footer.to_string())
        .replace("__BOTTOM__", &face.margin_bottom.to_string())
}

const SCRIPT: &str = include_str!("page_script.js");
