use super::*;

pub(super) fn fitted_tick(same: bool, awaiting: bool) -> crate::visit::FrameTick {
    let mut tick = crate::visit::FrameTick::new(same, true, true, true, true, awaiting);
    tick.shown = 4;
    tick.pages = 40;
    tick
}

pub(super) fn route_figure(
    reader: &mut crate::visit::Reader,
    kept: &mut Option<String>,
    lost: &mut bool,
    post: &serde_json::Value,
    href: &str,
    store: &mut SettingsBook<'_>,
) -> crate::visit::Apply {
    let applied = crate::visit::handle_page(reader, post, href, store);
    let known = reader.figure.clone();
    crate::visit::keep_message_figure(kept, lost, post, reader.probe, known.as_deref());
    crate::visit::remember_figure(reader, crate::visit::found_figure(kept.clone(), *lost));
    applied
}

pub(super) fn apply_posts(
    reader: &mut crate::visit::Reader,
    posts: &[serde_json::Value],
    href: &str,
    store: &mut SettingsBook<'_>,
    mut shown: u32,
    mut pages: u32,
    mut turning: bool,
) -> (u32, u32, bool) {
    for post in posts {
        crate::visit::handle_page(reader, post, href, store);
        if post.get("frames").is_some() {
            turning = false;
        }
        if let Some(page) = post["page"].as_u64() {
            shown = page as u32;
        }
        if let Some(count) = post["pages"].as_u64() {
            pages = count as u32;
        }
    }
    (shown, pages, turning)
}

pub(super) fn read_posts(stdout: &mut impl std::io::BufRead) -> Vec<serde_json::Value> {
    let mut line = String::new();
    stdout.read_line(&mut line).expect("node");
    let value: serde_json::Value = serde_json::from_str(&line).expect(&line);
    value["posts"].as_array().cloned().unwrap_or_default()
}

pub(super) fn read_step(
    stdin: &mut impl std::io::Write,
    stdout: &mut impl std::io::BufRead,
    command: &str,
) -> Vec<serde_json::Value> {
    read_answered(stdin, stdout, command).0
}

pub(super) fn read_answered(
    stdin: &mut impl std::io::Write,
    stdout: &mut impl std::io::BufRead,
    command: &str,
) -> (Vec<serde_json::Value>, String) {
    writeln_cmd(stdin, command);
    let mut line = String::new();
    stdout.read_line(&mut line).expect("node");
    let value: serde_json::Value = serde_json::from_str(&line).expect(&line);
    let posts = value["posts"].as_array().cloned().unwrap_or_default();
    let answer = value["answer"].as_str().unwrap_or("").to_string();
    (posts, answer)
}

pub(super) fn writeln_cmd(stdin: &mut impl std::io::Write, command: &str) {
    stdin.write_all(command.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    stdin.flush().unwrap();
}

pub(super) fn screen_page(posts: &[serde_json::Value]) -> u32 {
    posts
        .iter()
        .rev()
        .find_map(|post| post["page"].as_u64())
        .expect("screen") as u32
}

pub(super) fn one_line(script: &str) -> String {
    script.replace(['\n', '\r'], " ")
}

pub(super) fn read_frame(
    stdin: &mut impl std::io::Write,
    stdout: &mut impl std::io::BufRead,
    command: &str,
) -> (Vec<serde_json::Value>, String, u32) {
    writeln_cmd(stdin, command);
    let mut line = String::new();
    stdout.read_line(&mut line).expect("node");
    let value: serde_json::Value = serde_json::from_str(&line).expect(&line);
    let posts = value["posts"].as_array().cloned().unwrap_or_default();
    let answer = value["answer"].as_str().unwrap_or("").to_string();
    let column = value["column"].as_u64().expect("column") as u32;
    (posts, answer, column)
}

pub(super) fn script_answer(raw: &str) -> String {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|value| value["answer"].as_str().map(str::to_string))
        .unwrap_or_else(|| raw.to_string())
}

pub(super) const COLUMN_CHARS: &str = r#"
if (window.__text == null) window.__text = "a".repeat(5000);
if (!window.__dead) window.__dead = function () { return false; };
if (!window.__images) window.__images = [];
function columnNode() {
  var text = window.__text || "";
  var n = window.__textNode;
  if (!n) {
    n = { nodeType: 3, parentNode: document.body, parentElement: document.body };
    window.__textNode = n;
  }
  n.textContent = text;
  n.nodeValue = text;
  document.body.firstChild = n;
  document.body.textContent = text;
  return n;
}
document.createTreeWalker = function () {
  var sent = false;
  return { currentNode: columnNode(), nextNode: function () {
    var n = columnNode();
    if (sent || !(n.textContent || "").length) return null;
    sent = true;
    this.currentNode = n;
    return n;
  } };
};
document.createRange = function () {
  var start = 0;
  return {
    setStart: function (_n, offset) { start = offset; },
    setEnd: function () {},
    selectNodeContents: function () { start = 0; },
    getClientRects: function () {
      var rect = this.getBoundingClientRect();
      return rect.width ? [rect] : [];
    },
    getBoundingClientRect: function () {
      if (window.__dead(start)) return { left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0 };
      var left = start * 10 - (document.body.scrollLeft || 0);
      var top = window.__lineTop == null ? 40 : window.__lineTop;
      var bottom = window.__lineBottom == null ? 60 : window.__lineBottom;
      return { left: left, right: left + 10, top: top, bottom: bottom, width: 10, height: 20 };
    }
  };
};
document.caretRangeFromPoint = function (x, y) {
  if (!window.__caretHit) return null;
  var top = window.__lineTop == null ? 40 : window.__lineTop;
  var bottom = window.__lineBottom == null ? 60 : window.__lineBottom;
  if (y < top || y >= bottom) return null;
  var n = columnNode();
  var index = Math.floor(((document.body.scrollLeft || 0) + x) / 10);
  if (index < 0 || index >= (n.textContent || "").length) return null;
  if (window.__dead(index)) return null;
  return { startContainer: n, startOffset: index };
};
document.querySelectorAll = function (sel) {
  var images = window.__images || [];
  if (sel === "img, svg") return images.slice();
  if (sel === "img") return images.filter(function (el) { return String(el.tagName).toLowerCase() === "img"; });
  if (sel === "svg") return images.filter(function (el) { return String(el.tagName).toLowerCase() === "svg"; });
  return [];
};
columnNode();
"#;

pub(super) const PAGE_WALK_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: 'word', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 80000,
    appendChild(child){ if (child) child.parentNode = this; }, prepend(){}, remove(){},
    querySelector(){ return null; }, querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; }, parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
rootEl.scrollWidth = 80000;
body.scrollWidth = 80000;
global.document = {
  createElement: () => el(), documentElement: rootEl, head: el(), body,
  querySelectorAll: () => [], querySelector: () => null, getElementById: () => null,
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){}, caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
global.addEventListener = (type, fn) => {
  (listeners[type] ||= []).push(fn);
};
global.dispatchEvent = (event) => {
  fire(event && event.type, event || {});
};
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function emit(value) {
  const w = Math.max(1, Math.round(window.innerWidth));
  value.column = Math.round((body.scrollLeft || 0) / w) + 1;
  value.scroll = body.scrollLeft || 0;
  value.width = w;
  fs.writeSync(1, JSON.stringify(value) + "\n");
}
eval(script);
flush();
flush();
emit({ posts: posts.slice() });
const readline = require('readline');
const rl = readline.createInterface({ input: process.stdin });
function drain() {
  for (let i = 0; i < 8 && raf.length; i++) flush();
}
rl.on('line', (line) => {
  if (line === 'quit') process.exit(0);
  posts.length = 0;
  let answer = null;
  if (line.startsWith('keydown ')) {
    fire('keydown', Object.assign({ repeat: false, shiftKey: false, preventDefault() {} }, JSON.parse(line.slice(8))));
  } else if (line === 'frame') {
    global.__now += 1000;
    const fn = raf.shift();
    if (fn) fn(global.__now);
  } else if (line.startsWith('click ')) {
    const spec = JSON.parse(line.slice(6));
    fire('mousedown', { button: 0, clientX: spec.clientX, clientY: spec.clientY || 0 });
    fire('click', Object.assign({ button: 0, preventDefault() {} }, spec));
  } else {
    const defer = line.startsWith('now ');
    answer = eval(defer ? line.slice(4) : line);
  }
  if (!line.startsWith('now ') && line !== 'frame') drain();
  emit({ posts: posts.slice(), answer: answer == null ? null : String(answer) });
});
"#;

mod suite_1;
mod suite_2;
mod suite_3;
mod suite_4;
mod suite_5;
mod suite_6;
mod suite_7;
