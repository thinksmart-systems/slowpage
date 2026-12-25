use std::cell::{Cell, RefCell};
use std::ffi::{c_void, CStr};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

pub fn mark_process_start() {
    let _ = PROCESS_START.get_or_init(Instant::now);
}

fn since_process_ms() -> Option<f64> {
    PROCESS_START
        .get()
        .map(|start| start.elapsed().as_secs_f64() * 1000.0)
}

use block2::RcBlock;
use nsh_platform_macos::objc2::rc::{Allocated, Retained};
use nsh_platform_macos::objc2::runtime::{AnyClass, AnyObject};
use nsh_platform_macos::objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use nsh_platform_macos::objc2_foundation::{NSObjectProtocol, NSRect, NSSize, NSString};
use objc2_foundation::NSData;
use spike_epub::{normalize_href, pack, PackedBook};
use spike_report::Anchor;

const PAGE_JS: &str = r#"
(function () {
    const style = document.createElement('style');
  style.textContent = `
    mark.spike { background: rgba(255, 214, 64, 0.55); color: inherit; }
  `;
  document.documentElement.appendChild(style);
  const root = document.body;
  function box() {
    const w = Math.max(1, window.innerWidth);
    const pages = Math.max(1, Math.round(root.scrollWidth / w));
    const page = Math.min(pages, Math.round(root.scrollLeft / w) + 1);
    return { page: page, pages: pages, left: pages - page };
  }
  window.spikeBox = box;
  function report() {
    if (window.spikeOwnsBox) return;
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify(box()));
  }
  window.spikeTurn = function (delta) {
    const t = performance.now();
    const w = Math.max(1, window.innerWidth);
    root.scrollLeft = Math.max(0, root.scrollLeft + delta * w);
    const b = box();
    b.ms = performance.now() - t;
    report();
    return JSON.stringify(b);
  };
  requestAnimationFrame(report);
  function offsets(range) {
    const pre = range.cloneRange();
    pre.selectNodeContents(root);
    pre.setEnd(range.startContainer, range.startOffset);
    const start = pre.toString().length;
    const text = range.toString();
    return { start: start, end: start + text.length, text: text };
  }
  window.spikePaint = function (start, end) {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let seen = 0;
    let sNode = null, sOff = 0, eNode = null, eOff = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const next = seen + node.textContent.length;
      if (!sNode && next > start) { sNode = node; sOff = start - seen; }
      if (!eNode && next >= end) { eNode = node; eOff = end - seen; break; }
      seen = next;
    }
    if (!sNode || !eNode) return 'miss';
    document.querySelectorAll('mark.spike').forEach((m) => {
      const parent = m.parentNode;
      while (m.firstChild) parent.insertBefore(m.firstChild, m);
      parent.removeChild(m);
    });
    const range = document.createRange();
    range.setStart(sNode, sOff);
    range.setEnd(eNode, eOff);
    const mark = document.createElement('mark');
    mark.className = 'spike';
    try { range.surroundContents(mark); } catch (e) { return 'split'; }
    return 'ok';
  };
  document.addEventListener('mouseup', function () {
    if (window.spikeOwnsBox) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
    const hit = offsets(sel.getRangeAt(0));
    if (!hit.text.trim()) return;
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify(hit));
  });
})();
"#;

extern "C" {
    fn dlopen(filename: *const i8, flags: i32) -> *mut c_void;
}

fn ensure_webkit() {
    unsafe {
        dlopen(
            c"/System/Library/Frameworks/WebKit.framework/WebKit".as_ptr(),
            1,
        );
    }
}

fn class(name: &CStr) -> &'static AnyClass {
    AnyClass::get(name).unwrap_or_else(|| panic!("missing Objective-C class {name:?}"))
}

fn poke(handler: &WebHandler) {
    let host = handler.ivars().host.get();
    if host.is_null() {
        return;
    }
    unsafe {
        let _: () = msg_send![host, setNeedsDisplay: true];
    }
}

struct Files {
    book: PackedBook,
}

struct HandlerIvars {
    files: Rc<Files>,
    inbox: Rc<RefCell<Inbox>>,
    href: RefCell<String>,
    opened: Instant,
    host: std::cell::Cell<*mut AnyObject>,
    language: String,
    breaks: Rc<RefCell<crate::breaks::BreakStore>>,
    reports: Cell<bool>,
    chapter_started: Cell<Option<Instant>>,
    chapter_armed: Cell<bool>,
    page_target: Cell<f64>,
    hook: RefCell<Option<Rc<dyn Fn(&serde_json::Value)>>>,
}

mod inbox;
pub(crate) use inbox::write_inbox;
pub use inbox::Inbox;
use inbox::{note_selection, WebHandler};

fn eval(web: &AnyObject, js: &str, inbox: Rc<RefCell<Inbox>>, href: String, turn: bool) {
    let js = NSString::from_str(js);
    let block = RcBlock::new(move |value: *mut AnyObject, _error: *mut AnyObject| {
        if value.is_null() {
            return;
        }
        let text = unsafe {
            let desc: Retained<NSString> = msg_send![value, description];
            desc.to_string()
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        if parsed.get("swipe").is_some() {
            if let Some(answer) = parsed["answer"].as_str() {
                let token = parsed["swipe"].as_u64().unwrap_or(0);
                SESSION
                    .with(|session| session.borrow_mut().reader.swipe.note_answer(token, answer));
            }
            return;
        }
        if let Some(answer) = parsed["answer"].as_str() {
            if !crate::visit::turn_accepted(answer) {
                inbox.borrow_mut().turn_declined = true;
            }
            return;
        }
        let mut inbox = inbox.borrow_mut();
        if let (Some(page), Some(pages)) = (parsed["page"].as_u64(), parsed["pages"].as_u64()) {
            inbox.pages = Some((page as usize, pages as usize));
            inbox.sentence = parsed["sentence"].as_u64().map(|offset| offset as u32);
        }
        if turn {
            if let Some(ms) = parsed["ms"].as_f64() {
                inbox.turn_ms.push(ms);
            }
        }
        if let Some(text) = parsed["text"].as_str() {
            if !text.trim().is_empty() && inbox.anchor.is_none() {
                inbox.anchor = Some(Anchor::Epub {
                    spine_href: href.clone(),
                    start: parsed["start"].as_u64().unwrap_or(0) as u32,
                    end: parsed["end"].as_u64().unwrap_or(0) as u32,
                    text: text.to_string(),
                });
                note_selection(&mut inbox, &parsed);
                if std::env::var("SPIKE_RELOAD").as_deref() == Ok("1") && !inbox.did_reload {
                    inbox.reload = true;
                }
                write_inbox(&inbox, &href);
            }
        }
    });
    unsafe {
        let _: () = msg_send![web, evaluateJavaScript: &*js, completionHandler: &*block];
    }
}

fn paper_edge() -> Retained<AnyObject> {
    unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class(c"NSView"), alloc];
        let view: Retained<AnyObject> = msg_send![alloc, initWithFrame: NSRect::ZERO];
        crate::chrome::paint_paper_layer(&view);
        view
    }
}

fn paint_web_backing(web: &AnyObject) {
    let (red, green, blue) = crate::reading::paper_rgb();
    let color = objc2_app_kit::NSColor::colorWithRed_green_blue_alpha(red, green, blue, 1.0);
    unsafe {
        // SPI. The public layer color and underPageBackgroundColor are replaced by the control background.
        let backing = sel!(_setBackgroundColor:);
        let has_backing: bool = msg_send![web, respondsToSelector: backing];
        if has_backing {
            let _: () = msg_send![web, _setBackgroundColor: &*color];
        } else {
            crate::chrome::paint_paper_layer(web);
        }
        let under = sel!(setUnderPageBackgroundColor:);
        let has_under: bool = msg_send![web, respondsToSelector: under];
        if has_under {
            let _: () = msg_send![web, setUnderPageBackgroundColor: &*color];
        }
    }
}

fn generate_csp_nonce() -> String {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NONCE_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let mut hasher = Sha256::new();
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(now.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub(crate) fn build_epub_csp_meta(nonce: &str) -> String {
    format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src epub: blob: data: file:; font-src epub: data:; style-src 'unsafe-inline' epub:; script-src 'nonce-{nonce}';\">"
    )
}

/// Escapes `</` as `<\/` (and `<!--` as `<\!--`) so untrusted strings embedded
/// inside inline `<script>` JSON literals can never break out of the script tag.
pub(crate) fn escape_inline_script_json(raw: &str) -> String {
    raw.replace("</", "<\\/").replace("<!--", "<\\!--")
}

/// Strips untrusted `<script ...>...</script>` elements from EPUB chapter HTML
/// before Slowpage injects its own nonce-authorized runtime scripts.
pub(crate) fn strip_untrusted_scripts(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes
                .get(i..i + 7)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"<script"))
            && bytes
                .get(i + 7)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            // Advance past the opening `<script ...>` tag (respecting quotes).
            let mut j = i + 7;
            let mut quote: Option<u8> = None;
            let mut self_closing = false;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = quote {
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    self_closing = j > i + 7 && bytes[j - 1] == b'/';
                    j += 1;
                    break;
                }
                j += 1;
            }
            if self_closing {
                i = j;
                continue;
            }
            // Skip until matching `</script ...>` or EOF.
            let mut k = j;
            let mut found_close = false;
            while k + 8 <= bytes.len() {
                if bytes[k] == b'<'
                    && bytes[k..k + 9.min(bytes.len() - k)]
                        .get(..9)
                        .is_some_and(|head| head.eq_ignore_ascii_case(b"</script>"))
                {
                    i = k + 9;
                    found_close = true;
                    break;
                }
                if bytes[k] == b'<'
                    && bytes
                        .get(k..k + 8)
                        .is_some_and(|head| head.eq_ignore_ascii_case(b"</script"))
                    && bytes
                        .get(k + 8)
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                {
                    let mut end = k + 8;
                    while end < bytes.len() && bytes[end] != b'>' {
                        end += 1;
                    }
                    i = (end + 1).min(bytes.len());
                    found_close = true;
                    break;
                }
                k += 1;
            }
            if !found_close {
                i = bytes.len();
            }
            continue;
        }
        let Some(ch) = html[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Allowlist for WKWebView navigation actions inside untrusted EPUB chapters.
/// Only local `epub:` book URLs and `about:blank` are permitted.
pub(crate) fn is_allowed_epub_navigation_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("epub://") || lower == "about:blank"
}

fn inject_csp_meta(html: &mut String, meta: &str) {
    let lower = html.to_ascii_lowercase();
    if let Some(head_at) = lower.find("<head") {
        if let Some(gt) = html[head_at..].find('>') {
            html.insert_str(head_at + gt + 1, meta);
            return;
        }
    }
    html.insert_str(0, meta);
}

fn inject(bytes: &[u8], language: &str, breaks: &str, bold: bool, doc: u64) -> Vec<u8> {
    let html = spike_epub::normalize_chapter(&String::from_utf8_lossy(bytes));
    let html = strip_untrusted_scripts(&html);
    let html = crate::reading::prepare_html(&html, language);
    let mut html = crate::bold_word::decorate(&html, bold);
    let nonce = generate_csp_nonce();
    let csp_meta = build_epub_csp_meta(&nonce);
    inject_csp_meta(&mut html, &csp_meta);
    let justify =
        crate::reading::justify_source(std::env::var("SPIKE_JUSTIFY").as_deref() != Ok("0"));
    let starts = if bold { "true" } else { "false" };
    let (load, fragment) = SESSION.with(|session| {
        let reader = &session.borrow().reader;
        (
            reader.restore_load,
            reader.fragment.clone().unwrap_or_default(),
        )
    });
    let fragment = escape_inline_script_json(
        &serde_json::to_string(&fragment).unwrap_or_else(|_| "\"\"".to_string()),
    );
    let breaks = escape_inline_script_json(breaks);
    let find = escape_inline_script_json(&FIND_BOOT.with(|slot| slot.borrow().clone()));
    let script = format!(
        "<script nonce=\"{nonce}\">window.spikeDoc={doc};window.__spikeBreaks={breaks};window.__spikeWordStarts={starts};window.__spikeStamp=(window.__spikeBreaks&&window.__spikeBreaks.stamp)||\"\";window.__spikeLoad={load};window.__spikeFragment={fragment};window.__spikeFindRanges={find};</script><script nonce=\"{nonce}\">{justify}</script><script nonce=\"{nonce}\">{PAGE_JS}</script><script nonce=\"{nonce}\">{}</script><script nonce=\"{nonce}\">if(window.spikeFind&&window.__spikeFindRanges)window.spikeFind(window.__spikeFindRanges);</script>",
        crate::reading::page_script(language)
    );
    if let Some(at) = html.to_ascii_lowercase().rfind("</body>") {
        html.insert_str(at, &script);
    } else {
        html.push_str(&script);
    }
    html.into_bytes()
}

fn mime_of(path: &str) -> &'static str {
    if path.ends_with(".css") {
        "text/css"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".jpg") || path.ends_with(".jpeg") {
        "image/jpeg"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".otf") {
        "font/otf"
    } else if path.ends_with(".ttf") {
        "font/ttf"
    } else if path.ends_with(".woff2") {
        "font/woff2"
    } else if path.ends_with(".woff") {
        "font/woff"
    } else if path.ends_with(".xhtml") || path.ends_with(".html") || path.ends_with(".htm") {
        "text/html"
    } else {
        "application/octet-stream"
    }
}

struct Slot {
    spine: Vec<String>,
    shown_web: Retained<AnyObject>,
    shown_edge: Retained<AnyObject>,
    shown_href: String,
    shown_index: usize,
    shown_handler: Retained<WebHandler>,
    inbox: Rc<RefCell<Inbox>>,
    scripted: bool,
    arrival: Option<chapter::Arrival>,
}

#[derive(Clone)]
pub struct WebChapter {
    slot: Rc<RefCell<Slot>>,
    pub inbox: Rc<RefCell<Inbox>>,
    pub declared: Option<(f64, f64)>,
    pub book_title: String,
}

impl WebChapter {
    pub fn open(parent: &AnyObject, path: &str, resume: &str) -> Result<Self, String> {
        ensure_webkit();
        let packed = pack(path)?;
        let spine = packed.spine.clone();
        let index = crate::visit::spine_index(&spine, resume);
        let href = spine
            .get(index)
            .cloned()
            .unwrap_or_else(|| packed.href.clone());
        let language = packed.language.clone();
        let declared = packed.declared_page;
        let book_title = packed.title.clone();
        let inbox = Rc::new(RefCell::new(Inbox {
            title: book_title.clone(),
            ..Inbox::default()
        }));
        let settings_path = crate::settings::path();
        let stamp = crate::breaks::PageStamp::resolve(
            &crate::settings::load(&settings_path),
            declared,
            crate::settings::bold_word_starts(&settings_path),
        );
        let mut store = crate::breaks::BreakStore::open(&crate::settings::support_dir());
        let book_id = crate::breaks::book_id(&packed.files);
        store.prepare(&book_id, &stamp);
        let breaks = Rc::new(RefCell::new(store));
        let mtm = nsh_platform_macos::objc2::MainThreadMarker::new().ok_or("main thread")?;
        let handler = mtm.alloc::<WebHandler>().set_ivars(HandlerIvars {
            files: Rc::new(Files { book: packed }),
            inbox: inbox.clone(),
            href: RefCell::new(href.clone()),
            opened: Instant::now(),
            host: std::cell::Cell::new(std::ptr::null_mut()),
            language,
            breaks,
            reports: Cell::new(true),
            chapter_started: Cell::new(None),
            chapter_armed: Cell::new(false),
            page_target: Cell::new(0.0),
            hook: RefCell::new(None),
        });
        let handler: Retained<WebHandler> = unsafe { msg_send![super(handler), init] };
        handler
            .ivars()
            .host
            .set(parent as *const AnyObject as *mut AnyObject);
        let config: Retained<AnyObject> =
            unsafe { msg_send![class(c"WKWebViewConfiguration"), new] };
        unsafe {
            let _: () = msg_send![&config, setURLSchemeHandler: &*handler, forURLScheme: &*NSString::from_str("epub")];
            let content: Retained<AnyObject> = msg_send![&config, userContentController];
            let _: () = msg_send![&content, addScriptMessageHandler: &*handler, name: &*NSString::from_str("spike")];
        }
        let alloc: Allocated<AnyObject> = unsafe { msg_send![class(c"WKWebView"), alloc] };
        let web: Retained<AnyObject> =
            unsafe { msg_send![alloc, initWithFrame: NSRect::ZERO, configuration: &*config] };
        paint_web_backing(&web);
        let edge = paper_edge();
        unsafe {
            let _: () = msg_send![&web, setNavigationDelegate: &*handler];
            let _: () = msg_send![parent, addSubview: &*web];
            let _: () = msg_send![parent, addSubview: &*edge];
            {
                let mut inbox = inbox.borrow_mut();
                inbox.claim_document();
            }
            let url = NSString::from_str(&format!("epub://book{href}"));
            let nsurl = objc2_foundation::NSURL::URLWithString(&url).ok_or("url")?;
            let request: Retained<AnyObject> =
                msg_send![class(c"NSURLRequest"), requestWithURL: &*nsurl];
            reset_restore_epoch(inbox.borrow().doc);
            let _: Option<Retained<AnyObject>> = msg_send![&web, loadRequest: &*request];
        }
        let slot = Rc::new(RefCell::new(Slot {
            spine,
            shown_web: web,
            shown_edge: edge,
            shown_href: href,
            shown_index: index,
            shown_handler: handler.clone(),
            inbox: inbox.clone(),
            scripted: false,
            arrival: None,
        }));
        let hooked = slot.clone();
        let hook: Rc<dyn Fn(&serde_json::Value)> = Rc::new(move |value| {
            if value["kind"] == "link" {
                on_link(&hooked, value);
                return;
            }
            if !chapter::turn(&hooked, value) {
                note_shown(&hooked, value);
            }
        });
        handler.ivars().hook.replace(Some(hook));
        Ok(WebChapter {
            slot,
            inbox,
            declared,
            book_title,
        })
    }

    fn shown(&self) -> (Retained<AnyObject>, Retained<AnyObject>, String) {
        let slot = self.slot.borrow();
        (
            slot.shown_web.clone(),
            slot.shown_edge.clone(),
            slot.shown_href.clone(),
        )
    }

    pub fn dismiss(&self) {
        let slot = self.slot.borrow();
        slot.shown_handler.ivars().reports.set(false);
        unsafe {
            let _: () = msg_send![&*slot.shown_web, removeFromSuperview];
            let _: () = msg_send![&*slot.shown_edge, removeFromSuperview];
        }
    }

    pub fn trim_changed(&self, trim_id: &str) {
        if self.declared.is_some() {
            return;
        }
        let settings_path = crate::settings::path();
        let stamp = crate::breaks::PageStamp::resolve(
            trim_id,
            None,
            crate::settings::bold_word_starts(&settings_path),
        );
        let token = serde_json::to_string(&stamp.token()).unwrap_or_else(|_| "\"\"".to_string());
        self.slot
            .borrow()
            .shown_handler
            .ivars()
            .breaks
            .borrow_mut()
            .retarget(&stamp);
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!(
                "window.__spikeStamp={token};window.spikeBreaksClear&&window.spikeBreaksClear()"
            ),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn place_at(&self, x: f64, y: f64, width: f64, height: f64, zoom: f64) {
        let (web, edge, _) = self.shown();
        place_pair(&web, &edge, x, y, width, height, zoom);
    }

    pub fn measure(&self, page: u32, probe: u64) {
        let (web, _, href) = self.shown();
        eval(
            &web,
            &crate::visit::hold_eval(page, probe),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn align(&self, id: &str) {
        self.drop_swipe();
        let quoted = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeAlign&&window.spikeAlign({quoted})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn paint_find(&self, ranges_json: &str) {
        set_find_boot(ranges_json);
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeFind&&window.spikeFind({ranges_json})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn clear_find(&self) {
        set_find_boot("[]");
        let (web, _, href) = self.shown();
        eval(
            &web,
            "window.spikeClearFind&&window.spikeClearFind()",
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn reveal(&self, offset: u32) {
        self.drop_swipe();
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeReveal&&window.spikeReveal({offset})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    /// A person chose this sentence in the chapter already open.
    /// The drop uses the epoch the page still has. The choice then advances
    /// that epoch, and the page is told the new one before it reveals.
    pub fn choose_sentence(&self, offset: u32) {
        let reduce = crate::material::reduce_motion();
        if reduce {
            self.drop_swipe();
        } else {
            let (web, _, href) = self.shown();
            eval(
                &web,
                "window.spikeHoldLeaf&&window.spikeHoldLeaf()",
                self.inbox.clone(),
                href,
                false,
            );
        }
        let Some(load) = SESSION.with(|session| {
            crate::visit::sentence_in_open_document(
                &mut session.borrow_mut().reader,
                offset,
                crate::visit::SentenceCause::Chosen,
            )
            .load
        }) else {
            return;
        };
        let reduce = if reduce { 1 } else { 0 };
        let ease = if reduce == 1 { 0 } else { 1 };
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!(
                "window.spikeReduce={reduce};window.spikeLoad&&window.spikeLoad({load});window.spikeReveal&&window.spikeReveal({offset},{ease})"
            ),
            self.inbox.clone(),
            href,
            false,
        );
    }

    /// The chosen row is the sentence already on screen. An older report does
    /// not write it, and the page can still post under the new epoch.
    pub fn retire_open_document(&self) {
        self.drop_swipe();
        let offset = SESSION.with(|session| session.borrow().reader.place.offset);
        let Some(load) = SESSION.with(|session| {
            crate::visit::sentence_in_open_document(
                &mut session.borrow_mut().reader,
                offset,
                crate::visit::SentenceCause::Chosen,
            )
            .load
        }) else {
            return;
        };
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeLoad&&window.spikeLoad({load})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn turn(&self, delta: i32, source: crate::visit::TurnSource) {
        self.inbox.borrow_mut().turn_started = Some(Instant::now());
        let (web, _, href) = self.shown();
        let (target, ack, load) = SESSION.with(|session| {
            let reader = &mut session.borrow_mut().reader;
            let ack = if source == crate::visit::TurnSource::Restore {
                let ack = reader.restore_ack;
                reader.restore_ack = false;
                ack
            } else {
                false
            };
            (reader.walk.unwrap_or(0), ack, reader.restore_load)
        });
        eval(
            &web,
            &crate::visit::turn_command(delta, source, target, ack, load),
            self.inbox.clone(),
            href,
            true,
        );
    }

    pub fn seek_page(&self, page: u32) {
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!(
                "window.spikeSeekPage && window.spikeSeekPage({})",
                page.max(1)
            ),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn drop_swipe(&self) {
        let (web, _, href) = self.shown();
        let load = SESSION.with(|session| session.borrow().reader.restore_load);
        eval(
            &web,
            &crate::visit::drop_command(load),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn follow(&self, offset: f64) {
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeFollow&&window.spikeFollow({offset})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn release_swipe(&self, delta: i32, token: u64) {
        // A blocked ease carries a direction and token 0. It is not a commit.
        let commit = token != 0;
        if commit {
            self.inbox.borrow_mut().turn_started = Some(Instant::now());
        }
        let (web, _, href) = self.shown();
        eval(
            &web,
            &if token == 0 && delta != 0 && {
                let slot = self.slot.borrow();
                if delta < 0 {
                    slot.shown_index > 0
                } else {
                    slot.shown_index + 1 < slot.spine.len()
                }
            } {
                format!("window.spikeFollowEnd&&window.spikeFollowEnd({delta},0,true)")
            } else {
                crate::visit::release_command(delta, token)
            },
            self.inbox.clone(),
            href,
            commit,
        );
    }

    pub fn set_anchors(&self, payload: &str) {
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeAnchors={payload};if(window.spikeReport)window.spikeReport();"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn set_footer(&self, num: &str, rest: &str) {
        let num = serde_json::to_string(num).unwrap_or_else(|_| "\"\"".to_string());
        let rest = serde_json::to_string(rest).unwrap_or_else(|_| "\"\"".to_string());
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikeFooter&&window.spikeFooter({num},{rest})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn href(&self) -> String {
        self.slot.borrow().shown_href.clone()
    }

    pub fn spine(&self) -> Vec<String> {
        self.slot.borrow().spine.clone()
    }

    pub fn show_chapter(&self, index: usize) -> Option<String> {
        let (web, href) = {
            let mut slot = self.slot.borrow_mut();
            let href = slot.spine.get(index)?.clone();
            slot.arrival = None;
            slot.shown_index = index;
            slot.shown_href = href.clone();
            let handler = slot.shown_handler.clone();
            handler.ivars().href.replace(href.clone());
            let mut inbox = slot.inbox.borrow_mut();
            inbox.pages = None;
            inbox.claim_document();
            inbox.view_h = 0.0;
            inbox.pinned = None;
            inbox.pin_missed = false;
            inbox.await_nav = true;
            inbox.nav_done = false;
            inbox.clear_figure();
            (slot.shown_web.clone(), href)
        };
        unsafe {
            let url = NSString::from_str(&format!("epub://book{href}"));
            if let Some(nsurl) = objc2_foundation::NSURL::URLWithString(&url) {
                let request: Retained<AnyObject> =
                    msg_send![class(c"NSURLRequest"), requestWithURL: &*nsurl];
                reset_restore_epoch(self.inbox.borrow().doc);
                let _: Option<Retained<AnyObject>> = msg_send![&web, loadRequest: &*request];
            }
        }
        Some(href)
    }

    pub fn set_opacity(&self, alpha: f64) {
        let (web, _, _) = self.shown();
        let alpha = alpha.clamp(0.0, 1.0);
        let hidden = alpha <= 0.001;
        unsafe {
            let _: () = msg_send![&web, setAlphaValue: alpha];
            let _: () = msg_send![&web, setHidden: hidden];
        }
    }

    pub fn set_ease(&self, moving: bool) {
        let (web, _, href) = self.shown();
        let flag = if moving { 1 } else { 0 };
        eval(
            &web,
            &format!("window.__spikeEase={flag};if(window.spikeEase)window.spikeEase({flag})"),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn set_page_target(&self, width: f64) {
        if !width.is_finite() || width <= 1.0 {
            return;
        }
        self.slot
            .borrow()
            .shown_handler
            .ivars()
            .page_target
            .set(width);
        let (web, _, href) = self.shown();
        eval(
            &web,
            &page_target_js(width),
            self.inbox.clone(),
            href,
            false,
        );
    }

    pub fn word_starts_changed(&self) {
        let settings_path = crate::settings::path();
        let stamp = crate::breaks::PageStamp::resolve(
            &crate::settings::load(&settings_path),
            self.declared,
            crate::settings::bold_word_starts(&settings_path),
        );
        self.slot
            .borrow()
            .shown_handler
            .ivars()
            .breaks
            .borrow_mut()
            .retarget(&stamp);
        self.reload_source();
    }

    pub fn reload_source(&self) {
        {
            let mut inbox = self.inbox.borrow_mut();
            inbox.claim_document();
            inbox.view_h = 0.0;
            inbox.clear_figure();
        }
        let (web, _, href) = self.shown();
        unsafe {
            let url = NSString::from_str(&format!("epub://book{href}"));
            if let Some(nsurl) = objc2_foundation::NSURL::URLWithString(&url) {
                let request: Retained<AnyObject> =
                    msg_send![class(c"NSURLRequest"), requestWithURL: &*nsurl];
                reset_restore_epoch(self.inbox.borrow().doc);
                let _: Option<Retained<AnyObject>> = msg_send![&web, loadRequest: &*request];
            }
        }
    }

    pub fn reload(&self) {
        {
            let mut inbox = self.inbox.borrow_mut();
            inbox.claim_document();
            inbox.view_h = 0.0;
            inbox.clear_figure();
        }
        let (web, _, _) = self.shown();
        reset_restore_epoch(self.inbox.borrow().doc);
        unsafe {
            let _: Option<Retained<AnyObject>> = msg_send![&web, reload];
        }
    }

    pub fn repaint(&self, start: u32, end: u32) {
        let (web, _, href) = self.shown();
        eval(
            &web,
            &format!("window.spikePaint({start}, {end})"),
            self.inbox.clone(),
            href,
            false,
        );
    }
}

fn page_target_js(width: f64) -> String {
    format!(
        "window.spikePageW={width};if(window.reflowPage)window.reflowPage();else if(window.spikeJustify)window.spikeJustify.onPageBoxChanged()"
    )
}

fn place_pair(
    web: &AnyObject,
    edge: &AnyObject,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    zoom: f64,
) {
    let cover = 4.0;
    unsafe {
        let _: () = msg_send![
            web,
            setFrame: NSRect::new(objc2_foundation::NSPoint::new(x, y), NSSize::new(width, height))
        ];
        let _: () = msg_send![web, setPageZoom: zoom];
        let _: () = msg_send![
            edge,
            setFrame: NSRect::new(
                objc2_foundation::NSPoint::new(x + width - cover, y),
                NSSize::new(cover, height)
            )
        ];
    }
}

fn apply_link_message(
    value: &serde_json::Value,
    href: &str,
    spine: &[String],
) -> crate::visit::Apply {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let book = session.book.clone();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &book,
        };
        crate::visit::handle_link_message(&mut session.reader, value, href, spine, &mut store)
    })
}

fn on_link(slot: &Rc<RefCell<Slot>>, value: &serde_json::Value) {
    let (href, spine, inbox) = {
        let slot = slot.borrow();
        (
            slot.shown_href.clone(),
            slot.spine.clone(),
            slot.inbox.clone(),
        )
    };
    let title = inbox.borrow().title.clone();
    let applied = apply_link_message(value, &href, &spine);
    if !applied.accepted {
        return;
    }
    spike_library::column::arm_nav(spike_library::column::NavIntent::Link);
    // The chapter command drops the gesture after the move is accepted.
    cancel_swipe();
    let chapter = WebChapter {
        slot: slot.clone(),
        inbox,
        declared: None,
        book_title: title,
    };
    match applied.go.unwrap_or(crate::visit::ChapterMove::Stay) {
        crate::visit::ChapterMove::Chapter { index, offset } => {
            let target = spine.get(index).map(String::as_str).unwrap_or("");
            if crate::visit::spine_key(target) != crate::visit::spine_key(&href) {
                let _ = chapter.show_chapter(index);
            } else if offset > 0 {
                chapter.choose_sentence(offset);
            } else if let Some(offset) = applied.reveal {
                chapter.choose_sentence(offset);
            }
        }
        crate::visit::ChapterMove::Reveal { offset } => chapter.choose_sentence(offset),
        crate::visit::ChapterMove::Stay => chapter.retire_open_document(),
        crate::visit::ChapterMove::Page { .. } => {}
    }
}

fn note_shown(slot: &Rc<RefCell<Slot>>, value: &serde_json::Value) {
    let launch = {
        let handler = slot.borrow().shown_handler.clone();
        let web = slot.borrow().shown_web.clone();
        let layout_ready = value["layout"]["ready"] == true;
        if value["page"].is_u64() && layout_ready && handler.ivars().chapter_armed.get() {
            let started = handler.ivars().chapter_started.replace(None);
            if let Some(started) = started {
                handler.ivars().chapter_armed.set(false);
                let mut inbox = handler.ivars().inbox.borrow_mut();
                inbox.chapter_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                let href = handler.ivars().href.borrow().clone();
                write_inbox(&inbox, &href);
            }
        }
        let mut launch = None;
        if std::env::var("SPIKE_NEXT").as_deref() == Ok("1") {
            let mut slot = slot.borrow_mut();
            if !slot.scripted {
                let ready = value["layout"]["ready"] == true && value["layout"]["tail"] == "done";
                let page_w = slot.inbox.borrow().page_w;
                let view_w = value["view_w"].as_f64().unwrap_or(0.0);
                let width_ok = page_w > 1.0 && (view_w - page_w).abs() < 1.0;
                if ready && width_ok {
                    if let Some(href) = slot.spine.get(slot.shown_index + 1).cloned() {
                        slot.scripted = true;
                        slot.shown_index += 1;
                        slot.shown_href = href.clone();
                        handler.ivars().href.replace(href.clone());
                        handler.ivars().chapter_started.set(Some(Instant::now()));
                        handler.ivars().chapter_armed.set(false);
                        {
                            let mut inbox = handler.ivars().inbox.borrow_mut();
                            inbox.chapter_ms = None;
                            inbox.clear_figure();
                            inbox.claim_document();
                        }
                        launch = Some((web, href));
                    }
                }
            }
        }
        launch
    };
    if let Some((web, href)) = launch {
        unsafe {
            let url = NSString::from_str(&format!("epub://book{href}"));
            if let Some(nsurl) = objc2_foundation::NSURL::URLWithString(&url) {
                let request: Retained<AnyObject> =
                    msg_send![class(c"NSURLRequest"), requestWithURL: &*nsurl];
                let doc = {
                    let held = slot.borrow();
                    let doc = held.inbox.borrow().doc;
                    doc
                };
                reset_restore_epoch(doc);
                let _: Option<Retained<AnyObject>> = msg_send![&web, loadRequest: &*request];
            }
        }
    }
}

mod session;
pub use session::*;
use session::{reset_restore_epoch, FIND_BOOT, SESSION, SWIPE_SHOWN};

mod chapter;
pub use chapter::take_epub_wheel;
