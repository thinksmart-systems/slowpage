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

fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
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

#[derive(Default)]
pub struct Inbox {
    pub pages: Option<(usize, usize)>,
    pub open_ms: Option<f64>,
    pub turn_ms: Vec<f64>,
    pub frame_ms: Vec<f64>,
    pub scripted_turn: bool,
    pub tofu: u32,
    pub cjk_gap: u32,
    pub scroll: f64,
    pub anchor: Option<Anchor>,
    pub selection_token: u64,
    pub selection_ready: bool,
    pub selection_page: u32,
    pub selection_start: u32,
    pub selection_end: u32,
    pub selection_text: String,
    pub selection_rects: Vec<(f64, f64, f64, f64)>,
    pub selection_right: f64,
    pub measures: Vec<spike_library::margin::FreshMeasure>,
    pub layout_gen: u64,
    pub layout_hold: u64,
    pub layout_zoom: f64,
    pub doc: u64,
    pub view_h: f64,
    pub ready: bool,
    pub reload: bool,
    pub did_reload: bool,
    pub turn_started: Option<Instant>,
    /// The last `turn_command` returned `no`. The poll latch clears; the walk stays.
    pub turn_declined: bool,
    pub hold: Option<u32>,
    pub hold_probe: u64,
    pub hold_missed: bool,
    pub figure: Option<String>,
    pub figure_lost: bool,
    pub sentence: Option<u32>,
    pub pinned: Option<u32>,
    pub pin_missed: bool,
    pub await_nav: bool,
    pub nav_done: bool,
    pub sample: Option<serde_json::Value>,
    pub gap_ratio: Option<f64>,
    pub page_w: f64,
    pub page_h: f64,
    pub page_x: f64,
    pub bar_w: f64,
    pub stage_w: f64,
    pub plain: String,
    pub bold_prefixes: Vec<String>,
    pub layout: Option<serde_json::Value>,
    pub page_ready_ms: Option<f64>,
    pub ready_since_process_ms: Option<f64>,
    pub chapter_ms: Option<f64>,
    pub break_source: Option<String>,
    pub view_w: f64,
    pub leaf: bool,
    pub trim: String,
    pub page_source: String,
    pub title: String,
    pub fill_gap: Option<f64>,
    pub line_h: Option<f64>,
    pub last_bottom: Option<f64>,
    pub footer_text_top: Option<f64>,
    pub footer_left: Option<f64>,
    pub footer_right: Option<f64>,
    pub footer_font: String,
    pub footer_variant: String,
    pub footer_size: String,
    pub measure_left: Option<f64>,
    pub measure_right: Option<f64>,
}

impl Inbox {
    pub(crate) fn keep_figure(
        &mut self,
        value: &serde_json::Value,
        probe: u64,
        known: Option<&str>,
    ) {
        crate::visit::keep_message_figure(
            &mut self.figure,
            &mut self.figure_lost,
            value,
            probe,
            known,
        );
    }

    pub(crate) fn clear_figure(&mut self) {
        crate::visit::drop_figure_mail(&mut self.figure, &mut self.figure_lost);
    }

    pub(crate) fn claim_document(&mut self) {
        spike_library::margin::claim_document(
            &mut self.doc,
            &mut self.layout_gen,
            &mut self.layout_hold,
            &mut self.measures,
        );
    }

    pub(crate) fn hold_layout(&mut self) {
        let gen = self.layout_gen;
        spike_library::margin::hold_layout(gen, &mut self.layout_hold, &mut self.measures);
    }

    pub(crate) fn take_place(&mut self, post: spike_library::margin::LayoutPost) -> bool {
        let frame = spike_library::margin::LayoutFrame {
            doc: self.doc,
            page_w: self.page_w,
            page_h: self.page_h,
            zoom: self.layout_zoom,
        };
        let hold = self.layout_hold;
        spike_library::margin::take_place(
            &frame,
            &mut self.layout_gen,
            hold,
            &mut self.measures,
            post,
        )
    }
}

define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HandlerIvars]
    struct WebHandler;

    unsafe impl NSObjectProtocol for WebHandler {}

    impl WebHandler {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start_task(&self, _web: &AnyObject, task: &AnyObject) {
            let req: Retained<AnyObject> = unsafe { msg_send![task, request] };
            let url: Retained<objc2_foundation::NSURL> = unsafe { msg_send![&req, URL] };
            let path = url.path().map(|s| s.to_string()).unwrap_or_default();
            let key = normalize_href(&path);
            let mime = mime_of(&key);
            let bytes = self.ivars().files.book.files.get(&key).cloned();
            unsafe {
                let Some(bytes) = bytes else {
                    let err: Retained<AnyObject> = msg_send![
                        class(c"NSError").unwrap(),
                        errorWithDomain: &*NSString::from_str("spike"),
                        code: 404isize,
                        userInfo: std::ptr::null::<AnyObject>()
                    ];
                    let _: () = msg_send![task, didFailWithError: &*err];
                    return;
                };
                let body = if key.ends_with(".xhtml") || key.ends_with(".html") || key.ends_with(".htm") {
                    let href = self.ivars().href.borrow().clone();
                    let breaks = self.ivars().breaks.borrow().slice_json(&href);
                    let on = crate::settings::bold_word_starts(&crate::settings::path());
                    let doc = self.ivars().inbox.borrow().doc;
                    inject(&bytes, &self.ivars().language, &breaks, on, doc)
                } else {
                    bytes
                };
                let resp_alloc: Allocated<AnyObject> = msg_send![class(c"NSURLResponse").unwrap(), alloc];
                let resp: Retained<AnyObject> = msg_send![
                    resp_alloc,
                    initWithURL: &*url,
                    MIMEType: &*NSString::from_str(mime),
                    expectedContentLength: body.len() as isize,
                    textEncodingName: &*NSString::from_str("utf-8")
                ];
                let data = NSData::with_bytes(&body);
                let _: () = msg_send![task, didReceiveResponse: &*resp];
                let _: () = msg_send![task, didReceiveData: &*data];
                let _: () = msg_send![task, didFinish];
            }
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop_task(&self, _web: &AnyObject, _task: &AnyObject) {}

        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn message(&self, controller: &AnyObject, message: &AnyObject) {
            let _ = controller;
            let body: Retained<NSString> = unsafe { msg_send![message, body] };
            let text = body.to_string();
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if value["kind"] == "breaks" {
                    let plans = crate::breaks::plans_from_json(&value);
                    let algo = value["algo"].as_str().unwrap_or("");
                    let stamp = value["stamp"].as_str().unwrap_or("");
                    let href = self.ivars().href.borrow().clone();
                    self.ivars().breaks.borrow_mut().harvest(&href, algo, stamp, plans);
                    return;
                }
                if !self.ivars().reports.get() {
                    return;
                }
                let route = crate::visit::script_route(&value);
                if route == crate::visit::ScriptRoute::Link {
                    if let Some(hook) = self.ivars().hook.borrow().clone() {
                        hook(&value);
                    }
                    return;
                }
                if route == crate::visit::ScriptRoute::Selection {
                    let href = self.ivars().href.borrow().clone();
                    let wrote = {
                        let mut inbox = self.ivars().inbox.borrow_mut();
                        record_epub_selection(&mut inbox, &href, &value)
                    };
                    if wrote {
                        write_inbox(&self.ivars().inbox.borrow(), &href);
                    }
                    return;
                }
                if route != crate::visit::ScriptRoute::Place {
                    return;
                }
                {
                    let live_doc = self.ivars().inbox.borrow().doc;
                    let posted_doc = value["doc"].as_u64().unwrap_or(0);
                    if !crate::visit::accept_place_message(
                        self.ivars().reports.get(),
                        live_doc,
                        posted_doc,
                    ) {
                        return;
                    }
                    let href = self.ivars().href.borrow().clone();
                    let report = crate::visit::page_report(&value);
                    let applied = handle_script(&value, &href);
                    {
                        let (probe, known) = SESSION.with(|session| {
                            let reader = &session.borrow().reader;
                            (reader.probe, reader.figure.clone())
                        });
                        let mut inbox = self.ivars().inbox.borrow_mut();
                        inbox.keep_figure(&value, probe, known.as_deref());
                    }
                    if !applied.paint {
                        return;
                    }
                    let turn = report.token.is_some() || (report.kind == "turn" && !report.chase);
                        if let (Some(page), Some(pages)) =
                        (value["page"].as_u64(), value["pages"].as_u64())
                    {
                        let mut inbox = self.ivars().inbox.borrow_mut();
                        let previous = inbox.pages;
                        inbox.pages = Some((page as usize, pages as usize));
                        let view_w = value["view_w"].as_f64().unwrap_or(0.0);
                        let view_h = value["view_h"].as_f64().unwrap_or(0.0);
                        let post = spike_library::margin::LayoutPost {
                            doc: value["doc"].as_u64().unwrap_or(0),
                            gen: value["layout_gen"].as_u64(),
                            view_w,
                            view_h,
                            anchors: value.get("anchors").map(crate::visit::fresh_measures),
                        };
                        let taken = inbox.take_place(post);
                        if taken {
                            if view_w > 0.0 {
                                inbox.view_w = view_w;
                            }
                            if view_h > 0.0 {
                                inbox.view_h = view_h;
                            }
                        }
                        inbox.sentence = value["sentence"].as_u64().map(|offset| offset as u32);
                        if !turn {
                            if let Some(missed) = value["missed"].as_bool() {
                                inbox.pin_missed = missed;
                            }
                            if let Some(pinned) = value["pinned"].as_u64() {
                                inbox.pinned = Some(pinned as u32);
                            }
                        }
                        if let Some(tofu) = value["tofu"].as_u64() {
                            inbox.tofu = tofu as u32;
                        }
                        if let Some(gap) = value["cjk_gap"].as_u64() {
                            inbox.cjk_gap = gap as u32;
                        }
                        if let Some(scroll) = value["sx"].as_f64() {
                            inbox.scroll = scroll;
                        }
                        if let Some(hold) = value["hold"].as_u64() {
                            inbox.hold = Some(hold as u32);
                            inbox.hold_probe = value["probe"].as_u64().unwrap_or(0);
                            inbox.hold_missed = false;
                            inbox.figure = None;
                            inbox.figure_lost = false;
                        } else if value["missed"].as_bool() == Some(true)
                            && value.get("pinned").is_none()
                            && value.get("figure").is_none()
                        {
                            let generation = value["probe"].as_u64().unwrap_or(0);
                            let current = SESSION.with(|session| session.borrow().reader.probe);
                            if generation == current {
                                inbox.hold = None;
                                inbox.hold_probe = generation;
                                inbox.hold_missed = true;
                            }
                        }
                        if value.get("sample").map(|item| !item.is_null()).unwrap_or(false) {
                            inbox.sample = Some(value["sample"].clone());
                        }
                        if let Some(source) = value["layout"]["break_source"].as_str() {
                            inbox.break_source = Some(source.to_string());
                        }
                        if value.get("layout").is_some_and(|item| !item.is_null()) {
                            if value["layout"]["gap_ratio"].is_null() {
                                inbox.gap_ratio = None;
                            } else if let Some(ratio) = value["layout"]["gap_ratio"].as_f64() {
                                inbox.gap_ratio = Some(ratio);
                            }
                            inbox.layout = Some(value["layout"].clone());
                        } else if let Some(ratio) = value["gap_ratio"].as_f64() {
                            inbox.gap_ratio = Some(ratio);
                        }
                        if inbox.page_ready_ms.is_none()
                            && value["layout"]["ready"] == true
                            && (inbox.view_w - inbox.page_w).abs() < 1.0
                            && inbox.page_w > 1.0
                        {
                            inbox.page_ready_ms =
                                Some(self.ivars().opened.elapsed().as_secs_f64() * 1000.0);
                            inbox.ready_since_process_ms = since_process_ms();
                        }
                        if let Some(leaf) = value["leaf"].as_bool() {
                            inbox.leaf = leaf;
                        }
                        inbox.fill_gap = value["fill_gap"].as_f64();
                        inbox.line_h = value["line_h"].as_f64();
                        inbox.last_bottom = value["last_bottom"].as_f64();
                        inbox.footer_text_top = value["footer_text_top"].as_f64();
                        inbox.footer_left = value["footer_left"].as_f64();
                        inbox.footer_right = value["footer_right"].as_f64();
                        if let Some(font) = value["footer_font"].as_str() {
                            inbox.footer_font = font.to_string();
                        }
                        if let Some(variant) = value["footer_variant"].as_str() {
                            inbox.footer_variant = variant.to_string();
                        }
                        if let Some(size) = value["footer_size"].as_str() {
                            inbox.footer_size = size.to_string();
                        }
                        inbox.measure_left = value["measure_left"].as_f64();
                        inbox.measure_right = value["measure_right"].as_f64();
                        if let Some(plain) = value["plain"].as_str() {
                            if !plain.is_empty() {
                                inbox.plain = plain.to_string();
                            }
                        }
                        if let Some(items) = value.get("bold_prefixes").and_then(|item| item.as_array())
                        {
                            inbox.bold_prefixes = items
                                .iter()
                                .filter_map(|item| item.as_str().map(str::to_string))
                                .collect();
                        }
                        if let Some(frames) = value.get("frames").and_then(|item| item.as_array()) {
                            inbox.frame_ms.extend(frames.iter().filter_map(|item| item.as_f64()));
                        }
                        if previous.is_some() && previous != inbox.pages {
                            if let Some(started) = inbox.turn_started.take() {
                                inbox.turn_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                            }
                        }
                        drop(inbox);
                        let href = self.ivars().href.borrow().clone();
                        write_inbox(&self.ivars().inbox.borrow(), &href);
                        crate::web::poke(self);
                        if let Some(hook) = self.ivars().hook.borrow().clone() {
                            hook(&value);
                        }
                        return;
                    }
                    return;
                }
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, web: &AnyObject, _nav: &AnyObject) {
            if self.ivars().chapter_started.get().is_some() {
                self.ivars().chapter_armed.set(true);
            }
            let target = self.ivars().page_target.get();
            if target > 1.0 {
                eval(
                    web,
                    &page_target_js(target),
                    self.ivars().inbox.clone(),
                    self.ivars().href.borrow().clone(),
                    false,
                );
            }
            if !self.ivars().reports.get() {
                return;
            }
            let waiting = self.ivars().inbox.borrow().await_nav;
            if waiting {
                let mut inbox = self.ivars().inbox.borrow_mut();
                inbox.await_nav = false;
                inbox.nav_done = true;
                inbox.pages = None;
            }
            let open_ms = self.ivars().opened.elapsed().as_secs_f64() * 1000.0;
            {
                let mut inbox = self.ivars().inbox.borrow_mut();
                if inbox.open_ms.is_none() {
                    inbox.open_ms = Some(open_ms);
                }
                inbox.ready = true;
            }
            unsafe {
                let superview: *mut AnyObject = msg_send![web, superview];
                if !superview.is_null() {
                    let _: () = msg_send![superview, setNeedsDisplay: true];
                }
            }
            eval(
                web,
                "JSON.stringify(window.spikeBox())",
                self.ivars().inbox.clone(),
                self.ivars().href.borrow().clone(),
                false,
            );
            if self.ivars().inbox.borrow().anchor.is_none()
                && std::env::var("SPIKE_SELECT").as_deref() == Ok("1")
            {
                let needle = std::env::var("SPIKE_NEEDLE").unwrap_or_else(|_| {
                    if self.ivars().href.borrow().contains("25271") || self.ivars().href.borrow().contains("OEBPS") {
                        "朝花夕拾".into()
                    } else {
                        "truth universally acknowledged".into()
                    }
                });
                let js = format!(
                    r#"(function() {{
                      const root = document.body;
                      const text = root.textContent || '';
                      const needle = {needle:?};
                      const at = text.indexOf(needle);
                      if (at < 0) return 'miss';
                      window.spikePaint(at, at + needle.length);
                      const hit = {{start: at, end: at + needle.length, text: needle}};
                      window.webkit.messageHandlers.spike.postMessage(JSON.stringify(hit));
                      return JSON.stringify(hit);
                    }})()"#
                );
                eval(
                    web,
                    &js,
                    self.ivars().inbox.clone(),
                    self.ivars().href.borrow().clone(),
                    false,
                );
            }
            let anchor = self.ivars().inbox.borrow().anchor.clone();
            if let Some(Anchor::Epub { start, end, .. }) = anchor {
                eval(
                    web,
                    &format!("window.spikePaint({start}, {end})"),
                    self.ivars().inbox.clone(),
                    self.ivars().href.borrow().clone(),
                    false,
                );
            }
        }
    }
);

fn record_epub_selection(inbox: &mut Inbox, href: &str, value: &serde_json::Value) -> bool {
    let start = value["start"].as_u64().unwrap_or(0) as u32;
    let end = value["end"].as_u64().unwrap_or(0) as u32;
    let selected = value["text"].as_str().unwrap_or("").to_string();
    if selected.trim().is_empty() {
        return false;
    }
    inbox.anchor = Some(Anchor::Epub {
        spine_href: href.to_string(),
        start,
        end,
        text: selected,
    });
    note_selection(inbox, value);
    if std::env::var("SPIKE_RELOAD").as_deref() == Ok("1") && !inbox.did_reload {
        inbox.reload = true;
    }
    true
}

fn note_selection(inbox: &mut Inbox, value: &serde_json::Value) {
    inbox.selection_token = inbox.selection_token.wrapping_add(1);
    if let Some(measure) = crate::visit::selection_measure(value) {
        inbox.selection_ready = true;
        inbox.selection_page = measure.page;
        inbox.selection_start = measure.start;
        inbox.selection_end = measure.end;
        inbox.selection_text = measure.text;
        inbox.selection_rects = measure.rects;
        inbox.selection_right = measure.text_right;
    } else {
        inbox.selection_ready = false;
        inbox.selection_page = 0;
        inbox.selection_start = 0;
        inbox.selection_end = 0;
        inbox.selection_text.clear();
        inbox.selection_rects.clear();
        inbox.selection_right = 0.0;
    }
}

pub(crate) fn write_inbox(inbox: &Inbox, href: &str) {
    if inbox.open_ms.is_none() && inbox.pages.is_none() && inbox.anchor.is_none() {
        return;
    }
    let _ = std::fs::create_dir_all(crate::verify_session::ipc_dir());
    // The two footer band fields are inserted after the macro. One more key
    // inside json! pushes serde_json past the crate recursion limit.
    let mut body = serde_json::json!({
        "href": href,
        "open_ms": inbox.open_ms,
        "turn_ms": inbox.turn_ms,
        "frame_ms": inbox.frame_ms,
        "frame_floor_ok": crate::reading::frames_within_floor(&inbox.frame_ms),
        "tofu": inbox.tofu,
        "cjk_gap": inbox.cjk_gap,
        "sx": inbox.scroll,
        "pages": inbox.pages,
        "anchor": inbox.anchor,
        "hold": inbox.hold,
        "pinned": inbox.pinned,
        "sample": inbox.sample,
        "gap_ratio": inbox.gap_ratio,
        "page_w": inbox.page_w,
        "page_h": inbox.page_h,
        "page_x": inbox.page_x,
        "bar_w": inbox.bar_w,
        "stage_w": inbox.stage_w,
        "plain": inbox.plain,
        "bold_prefixes": inbox.bold_prefixes,
        "layout": inbox.layout,
        "page_ready_ms": inbox.page_ready_ms,
        "since_process_ms": since_process_ms(),
        "ready_since_process_ms": inbox.ready_since_process_ms,
        "chapter_ms": inbox.chapter_ms,
        "break_source": inbox.break_source,
        "view_w": inbox.view_w,
        "leaf": inbox.leaf,
        "trim": inbox.trim,
        "page_source": inbox.page_source,
        "title": inbox.title,
        "fill_gap": inbox.fill_gap,
        "line_h": inbox.line_h,
        "footer_left": inbox.footer_left,
        "footer_right": inbox.footer_right,
        "footer_font": inbox.footer_font,
        "footer_variant": inbox.footer_variant,
        "footer_size": inbox.footer_size,
        "measure_left": inbox.measure_left,
        "measure_right": inbox.measure_right,
    });
    body["last_bottom"] = serde_json::json!(inbox.last_bottom);
    body["footer_text_top"] = serde_json::json!(inbox.footer_text_top);
    let _ = std::fs::write(
        crate::verify_session::ipc_path("webkit.json"),
        serde_json::to_string_pretty(&body).unwrap_or_default(),
    );
}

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
        let alloc: Allocated<AnyObject> = msg_send![class(c"NSView").unwrap(), alloc];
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

fn inject(bytes: &[u8], language: &str, breaks: &str, bold: bool, doc: u64) -> Vec<u8> {
    let html = spike_epub::normalize_chapter(&String::from_utf8_lossy(bytes));
    let html = crate::reading::prepare_html(&html, language);
    let mut html = crate::bold_word::decorate(&html, bold);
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
    let fragment = serde_json::to_string(&fragment).unwrap_or_else(|_| "\"\"".to_string());
    let find = FIND_BOOT.with(|slot| slot.borrow().clone());
    let script = format!(
        "<script>window.spikeDoc={doc};window.__spikeBreaks={breaks};window.__spikeWordStarts={starts};window.__spikeStamp=(window.__spikeBreaks&&window.__spikeBreaks.stamp)||\"\";window.__spikeLoad={load};window.__spikeFragment={fragment};window.__spikeFindRanges={find};</script><script>{justify}</script><script>{PAGE_JS}</script><script>{}</script><script>if(window.spikeFind&&window.__spikeFindRanges)window.spikeFind(window.__spikeFindRanges);</script>",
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
        let mtm = nsh_platform_macos::objc2::MainThreadMarker::new().expect("main");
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
            unsafe { msg_send![class(c"WKWebViewConfiguration").unwrap(), new] };
        unsafe {
            let _: () = msg_send![&config, setURLSchemeHandler: &*handler, forURLScheme: &*NSString::from_str("epub")];
            let content: Retained<AnyObject> = msg_send![&config, userContentController];
            let _: () = msg_send![&content, addScriptMessageHandler: &*handler, name: &*NSString::from_str("spike")];
        }
        let alloc: Allocated<AnyObject> = unsafe { msg_send![class(c"WKWebView").unwrap(), alloc] };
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
                msg_send![class(c"NSURLRequest").unwrap(), requestWithURL: &*nsurl];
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
        }));
        let hooked = slot.clone();
        let hook: Rc<dyn Fn(&serde_json::Value)> = Rc::new(move |value| {
            if value["kind"] == "link" {
                on_link(&hooked, value);
                return;
            }
            note_shown(&hooked, value);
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
            &crate::visit::release_command(delta, token),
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
                    msg_send![class(c"NSURLRequest").unwrap(), requestWithURL: &*nsurl];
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
                    msg_send![class(c"NSURLRequest").unwrap(), requestWithURL: &*nsurl];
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
                    msg_send![class(c"NSURLRequest").unwrap(), requestWithURL: &*nsurl];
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

struct Session {
    reader: crate::visit::Reader,
    book: String,
}

thread_local! {
    static SWIPE_SHOWN: RefCell<Option<WebChapter>> = const { RefCell::new(None) };
    static SESSION: RefCell<Session> = RefCell::new(Session {
        reader: crate::visit::Reader::default(),
        book: String::new(),
    });
}

/// The open book. EPUB writes use this path; a PDF page does not.
pub fn set_book(book: &str) {
    SESSION.with(|session| session.borrow_mut().book = book.to_string());
}

pub fn reader_has_back() -> bool {
    SESSION.with(|session| session.borrow().reader.back.is_some())
}

pub fn reader_place() -> crate::visit::ReadingPlace {
    SESSION.with(|session| session.borrow().reader.place.clone())
}

/// The typeset view has no page script. Contents and jumps still read this place.
pub fn remember_place(href: &str, page: u32, offset: u32) {
    SESSION.with(|session| {
        let place = &mut session.borrow_mut().reader.place;
        place.href = href.to_string();
        place.page = page.max(1);
        place.offset = offset;
    });
}

thread_local! {
    static READING_EXCERPT: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn set_reading_excerpt(text: &str) {
    READING_EXCERPT.with(|excerpt| {
        let mut slot = excerpt.borrow_mut();
        if *slot != text {
            *slot = text.to_string();
        }
    });
}

pub fn reading_excerpt() -> String {
    READING_EXCERPT.with(|excerpt| excerpt.borrow().clone())
}

pub fn reader_back() -> Option<crate::visit::ReadingPlace> {
    SESSION.with(|session| session.borrow().reader.back.clone())
}

pub fn set_reader_back(back: Option<crate::visit::ReadingPlace>) {
    SESSION.with(|session| session.borrow_mut().reader.back = back);
}

/// A same-file PDF GoTo uses the contents return. A bookmark or a search
/// jump that already filled the slot stays. The same page does not record one.
pub fn record_pdf_goto(here: u32, dest: u32) {
    let here_place = crate::visit::ReadingPlace {
        href: String::new(),
        page: here,
        offset: 0,
    };
    let dest_place = crate::visit::ReadingPlace {
        href: String::new(),
        page: dest,
        offset: 0,
    };
    let step = crate::visit::place_jump(&here_place, &dest_place, &[], reader_back());
    set_reader_back(step.back);
}

pub fn arm_jump(href: &str, offset: u32) {
    SESSION.with(|session| {
        let reader = &mut session.borrow_mut().reader;
        reader.jump_href = href.to_string();
        reader.jump_offset = Some(offset);
    });
}

thread_local! {
    static FIND_BOOT: RefCell<String> = RefCell::new("[]".to_string());
}

pub fn set_find_boot(ranges_json: &str) {
    let ranges = if ranges_json.trim().is_empty() {
        "[]".to_string()
    } else {
        ranges_json.to_string()
    };
    FIND_BOOT.with(|slot| *slot.borrow_mut() = ranges);
}

/// One parse, one apply, one settings write. The inbox is not consulted.
pub fn handle_script(value: &serde_json::Value, href: &str) -> crate::visit::Apply {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let book = session.book.clone();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &book,
        };
        crate::visit::handle_page(&mut session.reader, value, href, &mut store)
    })
}

pub fn turn_chapter(
    pick: isize,
    marks: &[crate::visit::ChapterMark],
    spine: &[String],
    href: &str,
) -> crate::visit::Apply {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let book = session.book.clone();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &book,
        };
        crate::visit::handle_chapter(&mut session.reader, pick, marks, spine, href, &mut store)
    })
}

pub fn open_reader(page: u32, offset: u32, href: &str, caret: bool) {
    SESSION.with(|session| {
        crate::visit::open_place(&mut session.borrow_mut().reader, page, offset, href, caret);
    });
}

pub fn reader_walk() -> Option<u32> {
    SESSION.with(|session| session.borrow().reader.walk)
}

/// The spike launcher's `SPIKE_AT`. The saved row stays the opened page.
pub fn prime_walk(page: u32) {
    SESSION.with(|session| {
        session.borrow_mut().reader.walk = crate::visit::resume_walk(page, 0);
    });
}

pub fn stop_walk() {
    SESSION.with(|session| crate::visit::stop_walk(&mut session.borrow_mut().reader));
}

/// A restore eval the page refused. One shot, so the next poll can run.
pub fn take_turn_declined(inbox: &RefCell<Inbox>) -> bool {
    let mut inbox = inbox.borrow_mut();
    let declined = inbox.turn_declined;
    inbox.turn_declined = false;
    declined
}

/// One poll of the reader's walk. Reaching the column clears it.
/// A caret read in flight does not chase and does not clear the walk.
pub fn poll_reader_walk(shown: u32, pages: u32, turning: bool) -> bool {
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let polled = crate::visit::poll_anchored(&mut session.reader, shown, pages, turning);
        polled.command.is_some()
    })
}

/// The caret read failed or timed out. Do not reveal character 0.
pub fn anchor_missed() {
    SESSION.with(|session| {
        session.borrow_mut().reader.anchoring = false;
    });
}

pub fn note_figure(id: Option<String>) {
    SESSION.with(|session| {
        crate::visit::remember_figure(&mut session.borrow_mut().reader, id);
    });
}

pub fn reader_figure() -> Option<String> {
    SESSION.with(|session| session.borrow().reader.figure.clone())
}

pub fn layout_frame(tick: crate::visit::FrameTick) -> crate::visit::DrawPlan {
    SESSION.with(|session| crate::visit::layout_frame(&mut session.borrow_mut().reader, tick))
}

pub fn take_reader_reveal() -> Option<u32> {
    SESSION.with(|session| crate::visit::take_reveal(&mut session.borrow_mut().reader))
}

/// The EPUB chapter the scroll monitor may move. A different chapter or no
/// chapter drops a gesture that was still on the previous page.
pub fn show_swipe_target(next: Option<WebChapter>) {
    let changed = SWIPE_SHOWN.with(|shown| match (shown.borrow().as_ref(), next.as_ref()) {
        (None, None) => false,
        (Some(old), Some(new)) => !Rc::ptr_eq(&old.slot, &new.slot) || old.href() != new.href(),
        _ => true,
    });
    if changed {
        cancel_swipe();
    }
    SWIPE_SHOWN.with(|shown| *shown.borrow_mut() = next);
}

/// Clear a live follow so a later finger-up cannot turn. Returns whether a
/// finger was actually down. A finger-up glide stays up: a key queues behind it.
pub fn abandon_swipe() -> bool {
    let live = SESSION.with(|session| session.borrow_mut().reader.swipe.abandon());
    if live {
        if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
            web.drop_swipe();
        }
    }
    live
}

/// Drop a follow or the finger-up glide. A chapter, reveal, return, resize,
/// reopen, or another book uses this. The glide must not seek or post later.
pub fn cancel_swipe() -> bool {
    let drop =
        SESSION.with(|session| crate::visit::retire_restore(&mut session.borrow_mut().reader));
    if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
        web.drop_swipe();
    }
    drop
}

pub fn cancel_placed_page() {
    SESSION.with(|session| {
        let _ = crate::visit::cancel_placed_page(&mut session.borrow_mut().reader);
    });
    if let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) {
        web.drop_swipe();
    }
}

fn reset_restore_epoch(doc: u64) {
    SESSION.with(|session| {
        crate::visit::claim_loaded_document(&mut session.borrow_mut().reader, doc);
    });
}

/// Handle one scroll-wheel sample while an EPUB page is showing.
/// True means the event was the page gesture and must not also reach the view.
pub fn take_epub_wheel(phase: u64, momentum: u64, dx: f64, dy: f64) -> bool {
    let Some(web) = SWIPE_SHOWN.with(|shown| shown.borrow().clone()) else {
        return false;
    };
    let (page, pages) = web
        .inbox
        .borrow()
        .pages
        .map(|(page, pages)| (page as u32, pages as u32))
        .unwrap_or((0, 0));
    let effect = SESSION.with(|session| {
        crate::visit::offer_while_reading(
            &mut session.borrow_mut().reader.swipe,
            crate::visit::WheelTick {
                finger: crate::visit::finger_bits(phase),
                momentum: momentum != 0,
                dx,
                dy,
            },
            page,
            pages,
            crate::ease::current(),
        )
    });
    if !matches!(effect, crate::visit::WheelMove::Pass) {
        spike_library::column::arm_nav(spike_library::column::NavIntent::Trackpad);
    }
    match effect {
        crate::visit::WheelMove::Pass => false,
        crate::visit::WheelMove::Swallow | crate::visit::WheelMove::Hold => true,
        crate::visit::WheelMove::Follow(offset) => {
            web.follow(offset);
            true
        }
        crate::visit::WheelMove::Commit(delta) => {
            let token =
                SESSION.with(|session| session.borrow().reader.swipe.commit_token().unwrap_or(0));
            web.release_swipe(delta, token);
            true
        }
        crate::visit::WheelMove::Ease(delta) => {
            web.release_swipe(delta, 0);
            true
        }
        crate::visit::WheelMove::Cancel => {
            web.release_swipe(0, 0);
            true
        }
    }
}
