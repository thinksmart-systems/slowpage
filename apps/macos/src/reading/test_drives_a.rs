pub(super) const RELEASE_GLIDE_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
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
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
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
window.webkit = { messageHandlers: { spike: { postMessage(){} } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const space = take();
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const arrow = take();
fire('click', { button: 0, clientX: 390, clientY: 100, preventDefault(){} });
const edge = take();
flush();
flush();
const key = { space, arrow, edge, scroll: body.scrollLeft };
fire('keydown', { key: ' ', shiftKey: true, repeat: false, preventDefault(){} });
key.after = take();

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollowDrop();
flush();
flush();
const droppedScroll = body.scrollLeft;
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const drop = { droppedScroll, after: take(), scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(-30);
window.spikeFollowEnd(0);
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
flush();
const cancel = { during: take(), scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollow(60);
window.spikeFollowEnd(1);
flush();
flush();
const again = { scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
again.after = take();

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollow(20);
window.spikeFollowEnd(0);
flush();
flush();
const ignored = { scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
ignored.after = take();

const holdPosts = [];
window.webkit.messageHandlers.spike.postMessage = (body) => { holdPosts.push(JSON.parse(body)); };
boot(); spy();
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const holdFirst = take();
fire('keydown', { key: 'ArrowRight', repeat: true, preventDefault(){} });
const holdNext = take();
fire('keydown', { key: 'ArrowRight', repeat: true, preventDefault(){} });
const holdAgain = take();
flush();
flush();
const hold = {
  answers: holdFirst.concat(holdNext, holdAgain),
  scroll: body.scrollLeft,
  turns: holdPosts.filter((post) => post.kind === "turn")
};
boot(); spy();
holdPosts.length = 0;
fire('keydown', { key: 'ArrowLeft', repeat: false, preventDefault(){} });
fire('keydown', { key: 'ArrowLeft', repeat: true, preventDefault(){} });
flush();
hold.edge = { scroll: body.scrollLeft, turns: holdPosts.filter((post) => post.kind === "turn").length };

console.log(JSON.stringify({ key, drop, cancel, again, ignored, hold }));
"#;

pub(super) const REVEAL_DURING_RELEASE: &str = r#"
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
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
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
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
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
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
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
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeReveal(800);
flush(); flush(); flush();
const reveal = {
  scroll: body.scrollLeft,
  unpinned: posts.filter(function (p) { return p.pinned == null; }).map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollowDrop();
flush(); flush(); flush();
const drop = { scroll: body.scrollLeft, posts: posts.length };

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const during = take();
flush(); flush();
const key = { during, scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
key.after = take();

console.log(JSON.stringify({ reveal, drop, key }));
"#;

pub(super) const COMMIT_TOKEN_DRIVE: &str = r#"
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
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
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
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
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
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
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
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }
function swipeOf() {
  const named = posts.filter(function (p) { return p.swipe != null; });
  return named.length ? named[named.length - 1].swipe : null;
}

function keyDuringSecondFinger(key, shift) {
  boot(); spy();
  window.spikeFollow(80);
  window.spikeFollowEnd(1, 7);
  window.spikeFollow(40);
  fire('keydown', { key: key, shiftKey: !!shift, repeat: false, preventDefault(){} });
  const during = take();
  flush(); flush();
  return { during, scroll: body.scrollLeft, swipe: swipeOf() };
}

const space = keyDuringSecondFinger(' ', false);
const arrow = keyDuringSecondFinger('ArrowRight', false);
const other = keyDuringSecondFinger('a', false);

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1, 7);
flush(); flush(); flush();
window.spikeFollowDrop();
const latePost = posts.filter(function (p) { return p.swipe != null; }).pop() || {};
const late = { swipe: latePost.swipe == null ? null : latePost.swipe, page: latePost.page == null ? null : latePost.page };

boot();
window.spikeFollow(80);
window.spikeReveal(800);
flush(); flush(); flush();
const reveal = {
  scroll: body.scrollLeft,
  unpinned: posts.filter(function (p) { return p.pinned == null; }).map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

console.log(JSON.stringify({ space, arrow, other, late, reveal }));
"#;

pub(super) const COMMIT_CHAIN_DRIVE: &str = r#"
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
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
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
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
function swipeOf(list) {
  return list.map(function (p) { return p.swipe == null ? null : p.swipe; });
}

boot();
const firstAnswer = window.spikeFollowEnd(1, 1);
const secondAnswer = window.spikeFollowEnd(1, 2);
flush(); flush(); flush();
const second = { first: firstAnswer, second: secondAnswer, swipes: swipeOf(posts), pages: posts.map(function (p) { return p.page; }), bodies: posts.filter(function (p) { return p.swipe != null; }) };

boot();
const queuedAnswer = window.spikeFollowEnd(1, 1);
const replaced = window.spikeFollowEnd(1, 2);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const dropped = posts.filter(function (p) { return p.dropped; }).map(function (p) { return p.swipe; });
flush(); flush(); flush();
const kept = posts.filter(function (p) { return !p.dropped; });
const key = { queuedAnswer, replaced, dropped, swipes: swipeOf(kept), pages: kept.map(function (p) { return p.page; }) };

boot();
window.spikeFollowEnd(1, 1);
window.spikeFollowEnd(1, 2);
flush();
window.spikeFollowDrop();
flush(); flush();
const beforeReveal = posts.slice();
window.spikeReveal(800);
flush(); flush(); flush();
const killed = {
  before: swipeOf(beforeReveal),
  pages: beforeReveal.map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

boot();
const answers = [];
for (let i = 1; i <= 128; i++) {
  answers.push(window.spikeFollowEnd(1, i));
  flush();
  flush();
}
const swipes = posts.map(function (p) { return p.swipe; }).filter(function (s) { return s != null; });
const long = { answers: answers[0], count: swipes.length, first: swipes[0], last: swipes[swipes.length - 1], swipes: swipes, bodies: posts.filter(function (p) { return p.swipe != null; }) };

console.log(JSON.stringify({ second, key, killed, long }));
"#;

pub(super) const LINK_CLICK_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = (el) => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal', display: el && el.display || 'block', visibility: el && el.visibility || 'visible' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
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
let mountedFooter = false;
rootEl.appendChild = child => { if (child.id === 'spike-footer') mountedFooter = true; };
const parent = { closest() { return null; } };
function text(value, hidden) {
  return { nodeType: 3, textContent: value, nodeValue: value, parentElement: parent, hidden: !!hidden, compareDocumentPosition(){ return 0; } };
}
const prefix = text('aaaa', false);
const noteSpaces = text('   ', false);
const noteText = text('Target', false);
const hidSpace = text(' ', true);
const zeroLetter = text('Z', true);
const tail = text('Tail', false);
const farText = text('Page', false);
const visHost = { parentElement: null, nodeType: 1, visibility: 'hidden', closest(){ return null; } };
const visText = { nodeType: 3, textContent: 'Hide', nodeValue: 'Hide', parentElement: visHost, compareDocumentPosition(){ return 0; } };
const note = { id: 'note', compareDocumentPosition(){ return 0; } };
const hid = { id: 'hid', compareDocumentPosition(){ return 0; } };
const zero = { id: 'zero', compareDocumentPosition(){ return 0; } };
const mark = { id: 'mark', compareDocumentPosition(node) { return node === tail ? 4 : 0; } };
const far = { id: 'far', compareDocumentPosition(){ return 0; } };
const vis = { id: 'vis', compareDocumentPosition(){ return 0; } };
const named = { id: '', compareDocumentPosition(node) { return node === tail ? 4 : 0; } };
function walker(list) {
  let i = -1;
  return {
    currentNode: null,
    nextNode() {
      i += 1;
      this.currentNode = list[i] || null;
      return i < list.length;
    },
  };
}
let bodyNodes = [prefix, noteSpaces, noteText];
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  location: { pathname: '/OEBPS/chapter.xhtml' },
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: (id) => (id === 'note' ? note : id === 'hid' ? hid : id === 'zero' ? zero : id === 'mark' ? mark : id === 'far' ? far : id === 'vis' ? vis : null),
  getElementsByName: (name) => (name === 'fn1' ? [named] : []),
  createTreeWalker: (root) => walker(root === note ? [noteSpaces, noteText] : root === hid ? [hidSpace] : root === zero ? [zeroLetter] : root === mark ? [] : root === named ? [] : root === far ? [farText] : root === vis ? [visText] : bodyNodes),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){
    let startNode = null;
    return {
      setStart(node){ startNode = node; },
      setEnd(){},
      selectNodeContents(node){ startNode = node; },
      getClientRects(){ return []; },
      getBoundingClientRect(){
        if (startNode && startNode.hidden) return { left:0, right:0, top:0, bottom:0, width:0, height:0 };
        if (startNode && startNode.far) return { left:2000, right:2008, top:-40, bottom:-30, width:8, height:10 };
        return { left:0, right:8, top:0, bottom:10, width:8, height:10 };
      },
    };
  },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
global.addEventListener = (type, fn) => { (listeners[type] = listeners[type] || []).push(fn); };
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
eval(script);
flush();
posts.length = 0;
const seen = [];
const orig = window.spikeTurn;
window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
function click(x, href, button, drag) {
  const before = posts.length;
  const target = { closest(sel) { return href && sel === 'a[href]' ? { getAttribute() { return href; } } : null; } };
  fire('mousedown', { button: button || 0, clientX: x, clientY: 80 });
  if (drag) fire('mousemove', { buttons: 1, clientX: x + 20, clientY: 80 });
  fire('click', { button: button || 0, clientX: x, clientY: 80, target, preventDefault(){} });
  return posts.slice(before).filter((post) => post.kind === 'link');
}
const link = click(200, '#note', 0, false);
const edgeLink = click(20, '#note', 0, false);
const turnsAfterLinks = seen.slice();
seen.length = 0;
click(390, null, 0, false);
const edgeText = seen[0] || '';
const dragBefore = posts.length;
click(20, '#note', 0, true);
const dragLinks = posts.slice(dragBefore).filter((post) => post.kind === 'link').length;
const otherBefore = posts.length;
click(20, '#note', 2, false);
const otherButton = posts.slice(otherBefore).filter((post) => post.kind === 'link').length;
const cross = click(200, 'next.xhtml#fn1', 0, false);
const encoded = click(200, '#%6Eote', 0, false);
const encodedFile = click(200, 'chapter%2Exhtml#%6Eote', 0, false);
const spaced = click(200, 'spaced%20name.xhtml#note', 0, false);
bodyNodes = [prefix, hidSpace];
const hidClick = click(200, '#hid', 0, false);
bodyNodes = [prefix, zeroLetter];
const zeroClick = click(200, '#zero', 0, false);
bodyNodes = [prefix, noteSpaces, noteText, tail];
const empty = click(200, '#mark', 0, false);
farText.far = true;
bodyNodes = [prefix, farText];
const farClick = click(200, '#far', 0, false);
bodyNodes = [prefix, visText];
const visClick = click(200, '#vis', 0, false);
bodyNodes = [prefix, noteSpaces, noteText, tail];
const namedClick = click(200, '#fn1', 0, false);
console.log(JSON.stringify({
  mountedFooter, acceptsFooter: typeof window.spikeFooter === 'function',
  link: link[0] || null,
  edgeLink: edgeLink[0] || null,
  turns: turnsAfterLinks,
  edgeText,
  dragLinks,
  otherButton,
  cross: cross[0] || null,
  encoded: encoded[0] || null,
  encodedFile: encodedFile[0] || null,
  spaced: spaced[0] || null,
  hid: hidClick[0] || null,
  zero: zeroClick[0] || null,
  empty: empty[0] || null,
  far: farClick[0] || null,
  vis: visClick[0] || null,
  named: namedClick[0] || null,
}));
"#;
