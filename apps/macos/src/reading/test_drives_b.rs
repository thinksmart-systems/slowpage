pub(super) const FRAGMENT_WAIT_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({
  position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px',
  fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal',
  display: 'block', visibility: 'visible'
});
let glyph = { left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0 };
function sized(w, h) { return { left: 0, right: w, top: 0, bottom: h, width: w, height: h }; }
const textNode = {
  nodeType: 3, textContent: '  Hello', nodeValue: '  Hello',
  parentElement: null
};
function el() {
  return {
    id: '', lang: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '',
    scrollLeft: 0, scrollWidth: 400,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getBoundingClientRect(){ return sized(400, 800); },
    closest(){ return null; },
    getContext(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: ''
  };
}
const body = el();
body.innerText = '  Hello';
textNode.parentElement = body;
const target = el();
target.id = 'fn1';
const rootEl = el();
function walker(list) {
  let i = -1;
  return {
    currentNode: null,
    nextNode() {
      i += 1;
      this.currentNode = list[i] || null;
      return i < list.length;
    }
  };
}
let present = true;
global.document = {
  createElement(){ return el(); },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll(){ return []; },
  querySelector(){ return null; },
  getElementById(id){ return present && id === 'fn1' ? target : null; },
  createTreeWalker(root){
    if (root === target || root === body) return walker([textNode]);
    return walker([]);
  },
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){
    return {
      setStart(){}, setEnd(){}, selectNodeContents(){},
      getClientRects(){ return []; },
      getBoundingClientRect(){ return glyph; }
    };
  }
};
global.NodeFilter = { SHOW_TEXT: 4 };
global.addEventListener = () => {};
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.__spikeLoad = 7;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function links() { return posts.filter((post) => post.kind === 'link'); }
function boot() {
  raf.length = 0;
  posts.length = 0;
  window.__spikeFragment = 'fn1';
  eval(script);
}
glyph = sized(0, 0);
present = true;
boot();
const before = links().length;
glyph = sized(8, 12);
const batch = raf.splice(0, raf.length);
for (const fn of batch) fn(0);
const waitedLink = links()[0] || null;
glyph = sized(8, 12);
present = true;
boot();
const readyLink = links()[0] || null;
const readySync = links().length;
present = false;
boot();
const missingLink = links()[0] || null;
const missingSync = links().length;
console.log(JSON.stringify({
  waited: {
    before,
    measured: waitedLink && waitedLink.measured,
    offset: waitedLink && waitedLink.offset,
    raw: waitedLink && waitedLink.raw,
    auto: waitedLink && waitedLink.auto
  },
  ready: {
    measured: readyLink && readyLink.measured,
    offset: readyLink && readyLink.offset,
    sync: readySync
  },
  missing: {
    measured: missingLink && missingLink.measured,
    sync: missingSync
  }
}));
"#;

pub(super) const EDGE_EASE_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
const made = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal', display: 'block', visibility: 'visible' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
const footer = el();
footer.id = 'spike-footer';
global.document = {
  createElement() { const node = el(); made.push(node); return node; },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById(id) { return id === 'spike-footer' ? footer : null; },
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.__spikeLoad = 1;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function step(ms) {
  global.__now += ms;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  posts.length = 0;
  made.length = 0;
  global.__now = 0;
  body.scrollLeft = 0;
  body.scrollWidth = 1600;
  body.style.transform = '';
  rootEl.style.transform = '';
  footer.style.transform = '';
  window.__spikeLoad = 1;
  window.__spikeEase = 0;
  eval(script);
  step(0);
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }
function press(key, shift) {
  fire('keydown', { key, shiftKey: !!shift, repeat: false, preventDefault(){} });
  return take();
}
function sample() {
  const start = body.style.transform;
  step(0);
  const at0 = body.style.transform;
  step(40);
  const at40 = body.style.transform;
  step(40);
  const at80 = body.style.transform;
  step(80);
  const at160 = body.style.transform;
  return {
    start, at0, at40, at80, at160,
    scroll: body.scrollLeft,
    html: rootEl.style.transform,
    footer: footer.style.transform,
  };
}
function turns() { return posts.filter((post) => post.kind === 'turn'); }

const caretNode = { nodeType: 3, textContent: 'sentence', nodeValue: 'sentence', parentElement: { closest(){ return null; } } };
const plainCaret = document.caretRangeFromPoint;
const plainWalker = document.createTreeWalker;
let caretHits = 0;
document.caretRangeFromPoint = () => {
  caretHits += 1;
  return { startContainer: caretNode, startOffset: 4 };
};
document.createTreeWalker = () => {
  let n = 0;
  return {
    currentNode: caretNode,
    nextNode() {
      n += 1;
      this.currentNode = caretNode;
      return n === 1;
    },
  };
};
boot();
caretHits = 0;
spy();
const backAnswers = press('ArrowLeft', false);
const backEase = sample();
const backTurns = turns();
const back = Object.assign({
  answers: backAnswers,
  turns: backTurns.length,
  edge: backTurns[0] && backTurns[0].edge,
  page: backTurns[0] && backTurns[0].page,
  sentence: backTurns[0] && backTurns[0].sentence,
  frames: backTurns[0] && backTurns[0].frames && backTurns[0].frames.length,
  caret: caretHits,
}, backEase);
document.caretRangeFromPoint = plainCaret;
document.createTreeWalker = plainWalker;

boot(); spy();
press(' ', true);
const shift = sample();

boot(); spy();
body.scrollWidth = 400;
press('ArrowLeft', false);
const onlyBack = sample();
press('ArrowRight', false);
const onlyForward = sample();
const only = { back: onlyBack.at80, forward: onlyForward.at80, scroll: body.scrollLeft };

boot(); spy();
press(' ', false);
const spaceNow = { scrollNow: body.scrollLeft };
sample();
const space = { scrollNow: spaceNow.scrollNow, scroll: body.scrollLeft, transform: body.style.transform };

boot(); spy();
fire('click', { button: 0, clientX: 20, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
const edge = sample();

boot(); spy();
fire('click', { button: 0, clientX: 390, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
const rightNow = { scrollNow: body.scrollLeft };
sample();
const right = { scrollNow: rightNow.scrollNow, scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(-40);
const trackAnswer = window.spikeFollowEnd(-1);
const trackEase = sample();
const track = { answer: trackAnswer, at80: trackEase.at80, scroll: trackEase.scroll, turns: turns().length };

boot(); spy();
window.spikeFollow(30);
const cancelAnswer = window.spikeFollowEnd(0);
const cancelEase = sample();
const cancel = { answer: cancelAnswer, at80: cancelEase.at80, end: cancelEase.at160, scroll: cancelEase.scroll };

boot(); spy();
press('ArrowRight', false);
const forwardNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
sample();
const forward = {
  scrollNow: forwardNow.scrollNow,
  transformNow: forwardNow.transformNow,
  scroll: body.scrollLeft,
  transform: body.style.transform,
  leaf: made.some((node) => node.id === 'spike-leaf'),
};

boot(); spy();
window.spikeSeekLast();
posts.length = 0;
press('ArrowRight', false);
const lastEase = sample();
const last = { at80: lastEase.at80, scroll: lastEase.scroll, end: lastEase.at160 };

boot(); spy();
fire('keydown', { key: 'ArrowLeft', shiftKey: false, repeat: false, preventDefault(){} });
fire('keydown', { key: 'ArrowLeft', shiftKey: false, repeat: false, preventDefault(){} });
const rapidAnswers = seen.slice();
const rapidEase = sample();
const rapid = { answers: rapidAnswers, turns: turns().length, scroll: rapidEase.scroll, end: rapidEase.at160 };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
press('ArrowRight', false);
const reverseNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
let reverseClean = body.style.transform !== 'translate3d(24px,0,0)';
for (let i = 0; i < 6; i++) {
  step(40);
  if (body.style.transform === 'translate3d(24px,0,0)') reverseClean = false;
}
const reverse = {
  scrollNow: reverseNow.scrollNow,
  transformNow: reverseNow.transformNow,
  scroll: body.scrollLeft,
  clean: reverseClean && body.style.transform === 'none',
};

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const dropMid = body.style.transform;
const dropTurns = turns().length;
window.spikeFollowDrop(window.__spikeLoad);
const dropAfter = body.style.transform;
step(200);
const drop = { mid: dropMid, after: dropAfter, later: body.style.transform, scroll: body.scrollLeft, turns: turns().length === dropTurns ? dropTurns : turns().length };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const revealBefore = turns().length;
window.spikeReveal(800);
const revealAfter = body.style.transform;
for (let i = 0; i < 6; i++) step(40);
const reveal = { after: revealAfter, later: body.style.transform, turns: turns().length - revealBefore };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const linkBefore = posts.length;
const anchor = { getAttribute(){ return 'next.xhtml#note'; }, closest(sel){ return sel === 'a[href]' ? anchor : null; } };
fire('click', { button: 0, clientX: 200, clientY: 100, target: anchor, preventDefault(){} });
const linkPost = posts.slice(linkBefore).find((post) => post.kind === 'link') || null;
window.spikeFollowDrop(window.__spikeLoad);
const linkAfter = body.style.transform;
step(200);
const link = { kind: linkPost && linkPost.kind, after: linkAfter, later: body.style.transform, turns: posts.slice(linkBefore).filter((post) => post.kind === 'turn').length };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40);
body.style.transform = 'none';
window.__spikeLoad = 2;
eval(script);
step(40);
const reload = { later: body.style.transform };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
window.spikeTurn(1, 'restore', 2, 1, window.__spikeLoad);
const restoreNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
let restoreClean = body.style.transform !== 'translate3d(24px,0,0)';
for (let i = 0; i < 6; i++) {
  step(40);
  if (body.style.transform === 'translate3d(24px,0,0)') restoreClean = false;
}
const restore = {
  scrollNow: restoreNow.scrollNow,
  transformNow: restoreNow.transformNow,
  clean: restoreClean && body.style.transform === 'none',
  scroll: body.scrollLeft,
};

boot(); spy();
window.__spikeEase = 1;
fire('click', { button: 0, clientX: 20, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
window.spikeFollow(80);
const easeHeld = { transform: body.style.transform, scroll: body.scrollLeft, turns: turns().length };
const easeEnd = window.spikeFollowEnd(1, 123);
const easeEndScroll = body.scrollLeft;
press('ArrowRight', false);
const easeKeyed = sample();
boot(); spy();
const glideAnswer = window.spikeFollowEnd(1, 7);
step(40);
window.spikeEase(1);
step(200);
const cutScroll = body.scrollLeft;
const cutPosts = posts.filter((item) => item && item.swipe && !item.dropped).length;
window.spikeEase(0);
const lateAnswer = window.spikeFollowEnd(1, 99);
const lateScroll = body.scrollLeft;
window.spikeFollow(30);
const freshAnswer = window.spikeFollowEnd(1, 5);
step(160);
const ease = {
  transform: easeHeld.transform,
  scroll: easeHeld.scroll,
  turns: easeHeld.turns,
  end: easeEnd,
  endScroll: easeEndScroll,
  keyScroll: easeKeyed.scroll,
  glide: glideAnswer,
  cutScroll: cutScroll,
  cutPosts: cutPosts,
  late: lateAnswer,
  lateScroll: lateScroll,
  fresh: freshAnswer,
  freshScroll: body.scrollLeft,
};

boot();
press('ArrowLeft', false);
const issued = turns()[0] && turns()[0].load;
window.spikeReveal(0);
press('ArrowLeft', false);
const held = turns()[turns().length - 1] && turns()[turns().length - 1].load;
window.spikeLoad(2);
posts.length = 0;
press('ArrowRight', false);
sample();
const epoch = { issued: issued, held: held, next: turns()[0] && turns()[0].load };

console.log(JSON.stringify({ back, shift, space, edge, right, track, cancel, forward, last, only, rapid, reverse, drop, reveal, link, reload, restore, ease, epoch }));
"#;

/// Node is not WebKit. This drive records the production script's mouseup and remeasure.
pub(super) const SELECTION_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
const text = {
  nodeType: 3,
  textContent: 'A\uD83D\uDE00B',
  nodeValue: 'A\uD83D\uDE00B',
  parentElement: null,
  parentNode: null,
};
let box = { left: 10, top: 20, width: 30, height: 16, right: 40, bottom: 36 };
function rectList() {
  return { length: 1, 0: box };
}
function makeRange() {
  const range = {
    startContainer: text,
    endContainer: text,
    startOffset: 0,
    endOffset: 4,
    setStart(node, off) { range.startContainer = node; range.startOffset = off; },
    setEnd(node, off) { range.endContainer = node; range.endOffset = off; },
    selectNodeContents(node) { range.startContainer = node; range.endContainer = node; range.startOffset = 0; range.endOffset = (node.textContent || '').length; },
    getClientRects: rectList,
    getBoundingClientRect() { return box; },
  };
  return range;
}
function el() {
  return {
    id: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '', lang: '',
    scrollLeft: 0, scrollWidth: 400,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left: 0, right: 400, top: 0, bottom: 800, width: 400, height: 800 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
body.textContent = 'A\uD83D\uDE00B';
body.innerText = 'A\uD83D\uDE00B';
body.nodeValue = 'A\uD83D\uDE00B';
text.parentElement = body;
text.parentNode = body;
const rootEl = el();
const footer = el();
footer.id = 'spike-footer';
const docListeners = {};
global.document = {
  createElement() { return el(); },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll() { return []; },
  querySelector() { return null; },
  getElementById(id) { return id === 'spike-footer' ? footer : null; },
  createTreeWalker() {
    let pending = text;
    const walker = {
      currentNode: text,
      nextNode() {
        if (!pending) return null;
        walker.currentNode = pending;
        pending = null;
        return walker.currentNode;
      },
    };
    return walker;
  },
  addEventListener(type, fn) { (docListeners[type] = docListeners[type] || []).push(fn); },
  caretRangeFromPoint() { return null; },
  createRange: makeRange,
};
let releaseFonts;
global.document.fonts = { ready: new Promise((resolve) => { releaseFonts = resolve; }) };
global.NodeFilter = { SHOW_TEXT: 4 };
global.getComputedStyle = () => new Proxy({
  position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px',
  fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal',
  display: 'block', visibility: 'visible',
}, { get(target, key) { return key in target ? target[key] : '0px'; } });
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => 0 };
const winListeners = {};
global.addEventListener = (type, fn) => { (winListeners[type] = winListeners[type] || []).push(fn); };
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.getSelection = () => ({
  rangeCount: 1,
  isCollapsed: false,
  getRangeAt() {
    const range = makeRange();
    range.startOffset = 0;
    range.endOffset = 4;
    return range;
  },
});
window.webkit = { messageHandlers: { spike: { postMessage(raw) { posts.push(JSON.parse(raw)); } } } };
eval(script);
window.spikeReport = function () { throw new Error("reflow must post from reflowPage"); };
(async () => {
  for (const fn of raf.splice(0)) fn(0);
  posts.length = 0;
  for (const fn of docListeners.mouseup || []) fn({});
  const posted = posts.find((item) => item.kind === 'selection');
  const first = window.spikeMeasure(0, 3);
  box = { left: 80, top: 20, width: 20, height: 16, right: 100, bottom: 36 };
  const moved = window.spikeMeasure(0, 3);
  box = { left: 400, top: 20, width: 20, height: 16, right: 420, bottom: 36 };
  const off = window.spikeMeasure(0, 3);
  if (!(winListeners.resize || []).length) throw new Error("resize listener missing");
  if (winListeners.resize[0] !== window.reflowPage) throw new Error("resize is not reflowPage");
  window.spikeAnchors = [{ id: 7, start: 0, end: 3 }];
  box = { left: 12, top: 44, width: 28, height: 18, right: 40, bottom: 62 };
  window.innerHeight = 900;
  posts.length = 0;
  for (const fn of winListeners.resize) fn({});
  const tallPost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  posts.length = 0;
  releaseFonts();
  await new Promise((resolve) => setImmediate(resolve));
  const fontPost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  box = { left: 18, top: 44, width: 22, height: 18, right: 40, bottom: 62 };
  window.innerWidth = 818;
  posts.length = 0;
  window.reflowPage();
  const widePost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  const pack = (item) => item ? { gen: item.layout_gen, view_w: item.view_w, view_h: item.view_h, anchor: item.anchors[0] } : null;
  console.log(JSON.stringify({ posted, first, moved, off, tall: pack(tallPost), font: pack(fontPost), wide: pack(widePost) }));
})().catch((err) => { console.error(err); process.exit(1); });
"#;
