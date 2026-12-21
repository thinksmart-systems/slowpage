
(function () {
  const fallback = document.createElement('style');
  fallback.id = 'spike-fallback-late';
  fallback.textContent = __FALLBACK__;
  (document.head || document.documentElement).prepend(fallback);
  const page = document.createElement('style');
  page.id = 'spike-page';
  page.textContent = __PAGE__;
  (document.head || document.documentElement).appendChild(page);
  document.documentElement.lang = "__LANG__";
  if (document.body) document.body.lang = "__LANG__";
  document.querySelectorAll('*').forEach(function (el) {
    if (el.closest && el.closest('#spike-footer')) return;
    if (getComputedStyle(el).position === 'fixed') {
      el.style.setProperty('position', 'absolute', 'important');
    }
  });
  (function keepEmDash() {
    const WJ = '\u2060';
    const nodes = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (!node.nodeValue || node.nodeValue.indexOf('\u2014') < 0) continue;
      if (node.parentElement && node.parentElement.closest('#spike-footer')) continue;
      nodes.push(node);
    }
    nodes.forEach(function (node) {
      const text = node.nodeValue;
      let next = '';
      for (let i = 0; i < text.length; i++) {
        const ch = text.charAt(i);
        if (ch === '\u2014' && i > 0 && text.charAt(i - 1) !== WJ) next += WJ;
        next += ch;
      }
      if (next !== text) node.nodeValue = next;
    });
  })();
  window.spikeOwnsBox = true;
  const DURATION = __MS__;
  const PAPER = "__PAPER__";
  const root = document.body;
  let busy = false;
  let queued = 0;
  let queuedToken = 0;
  let queuedSource = "";
  let flying = "";
  let flyingDelta = 0;
  let pageLoad = window.__spikeLoad | 0;
  let pendingUser = false;
  let commitToken = 0;
  let holdGoal = 0;
  let settled = 1;
  let shift = 0;
  let followX = 0;
  let followGen = 0;
  let easeCut = 0;
  let motion = 0;
  let committing = false;
  let measured = false;
  let layoutReport = null;
  let justifyReady = false;
  function seek(x) {
    shift = x;
    root.scrollLeft = x;
    document.documentElement.scrollLeft = x;
    root.style.transform = "none";
  }
  function pageWidth() {
    return Math.max(1, Math.round(window.innerWidth));
  }
  function columnStride() {
    return pageWidth();
  }
  const MARGIN_TOP = __TOP__;
  const MARGIN_BOTTOM = __BOTTOM__;
  function fitColumns() {
    const stride = columnStride();
    const content = Math.max(1, window.innerHeight - MARGIN_TOP - MARGIN_BOTTOM);
    root.style.setProperty('position', 'absolute', 'important');
    root.style.setProperty('top', MARGIN_TOP + 'px', 'important');
    root.style.setProperty('left', '0', 'important');
    root.style.setProperty('right', '0', 'important');
    root.style.setProperty('height', content + 'px', 'important');
    root.style.setProperty('padding', '0', 'important');
    root.style.setProperty('column-width', stride + 'px', 'important');
    root.style.setProperty('overflow', 'hidden', 'important');
    document.documentElement.style.setProperty('overflow', 'hidden', 'important');
    document.documentElement.style.setProperty('clip-path', 'inset(0)', 'important');
  }
  let layoutGen = 1;
  function reflowPage() {
    fitColumns();
    if (flying !== "restore") snapSettled();
    if (justifyReady && window.spikeJustify) window.spikeJustify.onPageBoxChanged();
    layoutGen++;
    post();
  }
  window.reflowPage = reflowPage;
  function ensureFooter() {
    let bar = document.getElementById('spike-footer');
    if (!bar) {
      bar = document.createElement('div');
      bar.id = 'spike-footer';
      bar.innerHTML = '<div class="row"><span class="num"></span><span class="rest"></span></div>';
    }
    if (bar.parentNode !== document.documentElement) document.documentElement.appendChild(bar);
    bar.style.setProperty('position', 'fixed', 'important');
    return bar;
  }
  const nativeFooter = __NATIVE_FOOTER__;
  if (!nativeFooter) window.spikeFooter = function (num, rest) {
    const bar = ensureFooter();
    const number = bar.querySelector('.num');
    const remain = bar.querySelector('.rest');
    if (number) number.textContent = num || '';
    if (remain) remain.textContent = rest || '';
  };
  function alignFooter() {
    const bar = ensureFooter();
    const probe = document.querySelector('p, h1, h2');
    if (!probe) return;
    const pcs = getComputedStyle(probe);
    const row = bar.querySelector('.row');
    if (row) {
      row.style.setProperty('margin-left', pcs.paddingLeft, 'important');
      row.style.setProperty('margin-right', pcs.paddingRight, 'important');
    }
  }
  function columnFill() {
    if (!nativeFooter) alignFooter();
    const line = parseFloat(getComputedStyle(root).lineHeight) || 32;
    const box = root.getBoundingClientRect();
    let last = 0;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (!(node.textContent || '').trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const rects = range.getClientRects();
      for (let i = 0; i < rects.length; i++) {
        const r = rects[i];
        if (r.width < 1 || r.bottom < box.top || r.top > box.bottom) continue;
        if (r.bottom > last) last = r.bottom;
      }
    }
    const footer = document.getElementById('spike-footer');
    const row = footer ? footer.querySelector('.row') : null;
    const rowBox = row ? row.getBoundingClientRect() : null;
    const barStyle = footer ? getComputedStyle(footer) : null;
    const textTops = [];
    if (footer) {
      footer.querySelectorAll('.num, .rest').forEach(function (el) {
        const box = el.getBoundingClientRect();
        if (box.height > 0) textTops.push(box.top);
      });
    }
    const footerTextTop = textTops.length ? Math.min.apply(null, textTops) : null;
    const probe = document.querySelector('p, h1, h2') || root;
    const pcs = getComputedStyle(probe);
    const padLeft = parseFloat(pcs.paddingLeft) || 0;
    const padRight = parseFloat(pcs.paddingRight) || 0;
    return {
      fill_gap: box.bottom - last,
      line_h: line,
      content_bottom: box.bottom,
      last_bottom: last,
      footer_left: rowBox ? rowBox.left : null,
      footer_right: rowBox ? rowBox.right : null,
      footer_text_top: footerTextTop,
      footer_font: barStyle ? barStyle.fontFamily : "",
      footer_variant: barStyle ? barStyle.fontVariantNumeric : "",
      footer_size: barStyle ? barStyle.fontSize : "",
      measure_left: padLeft,
      measure_right: window.innerWidth - padRight
    };
  }
  fitColumns();
  window.addEventListener('resize', reflowPage);
  function column() {
    const w = columnStride();
    const pages = Math.max(1, Math.round(Math.max(root.scrollWidth, shift + w) / w));
    const page = Math.min(pages, Math.round(shift / w) + 1);
    return { page: page, pages: pages, w: w };
  }
  function marks() {
    const text = document.body.innerText || "";
    let tofu = 0;
    let gap = 0;
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      if (c === 0xFFFD || c === 0x25A1 || (c >= 0xE000 && c <= 0xF8FF)) tofu++;
      if (i + 1 < text.length && cjk(c) && text[i + 1] === " ") {
        let j = i + 1;
        while (j < text.length && text[j] === " ") j++;
        if (j < text.length && cjk(text.charCodeAt(j))) gap++;
      }
    }
    return { tofu: tofu, cjk_gap: gap };
  }
  function cjk(c) {
    return (c >= 0x3400 && c <= 0x9FFF) || (c >= 0xF900 && c <= 0xFAFF) || (c >= 0x3001 && c <= 0x303F);
  }
  function sample() {
    const node = document.querySelector('p') || document.body;
    const cs = getComputedStyle(node);
    const body = getComputedStyle(document.body);
    let fontStatus = 'unknown';
    try {
      if (document.fonts && document.fonts.check('19px "Literata"')) fontStatus = 'loaded';
      else if (document.fonts) fontStatus = 'missing';
    } catch (err) {
      fontStatus = 'missing';
    }
    return {
      font: cs.fontFamily,
      size: cs.fontSize,
      leading: cs.lineHeight,
      indent: cs.textIndent,
      align: cs.textAlign,
      hanging: body.hangingPunctuation || body.webkitHangingPunctuation || "",
      autospace: body.textAutospace || "",
      fontStatus: fontStatus,
      background: body.backgroundColor
    };
  }
  function gapRatio() {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    if (!ctx) return 0;
    ctx.font = getComputedStyle(document.body).font;
    const normal = ctx.measureText(' ').width || 1;
    let max = normal;
    const paras = document.querySelectorAll('p');
    const count = Math.min(paras.length, 6);
    for (let i = 0; i < count; i++) {
      const walker = document.createTreeWalker(paras[i], NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        const node = walker.currentNode;
        const text = node.textContent || '';
        let spaces = 0;
        for (let at = 0; at < text.length && spaces < 30; at++) {
          if (text[at] !== ' ' || at === 0 || at + 1 >= text.length) continue;
          if (text[at - 1] === ' ' || text[at + 1] === ' ') continue;
          const left = document.createRange();
          left.setStart(node, at - 1);
          left.setEnd(node, at);
          const right = document.createRange();
          right.setStart(node, at + 1);
          right.setEnd(node, at + 2);
          const a = left.getBoundingClientRect();
          const b = right.getBoundingClientRect();
          if (!a.width || !b.width || Math.abs(a.top - b.top) > 2) continue;
          if (a.top < 0 || a.bottom > window.innerHeight || a.left < 0 || b.right > window.innerWidth) continue;
          const gap = b.left - a.right;
          if (gap > max) max = gap;
          spaces++;
        }
      }
    }
    return max / normal;
  }
  function post(extra) {
    const box = column();
    const fill = columnFill();
    const body = { page: busy ? settled : box.page, pages: box.pages, sx: root.scrollLeft, view_w: window.innerWidth, view_h: window.innerHeight, layout_gen: layoutGen, doc: window.spikeDoc|0, load: pageLoad, leaf: !!document.getElementById("spike-leaf"), sentence: heldOffset() };
    body.fill_gap = fill.fill_gap;
    body.line_h = fill.line_h;
    body.content_bottom = fill.content_bottom;
    body.last_bottom = fill.last_bottom;
    body.footer_text_top = fill.footer_text_top;
    body.footer_left = fill.footer_left;
    body.footer_right = fill.footer_right;
    body.footer_font = fill.footer_font;
    body.footer_variant = fill.footer_variant;
    body.footer_size = fill.footer_size;
    body.measure_left = fill.measure_left;
    body.measure_right = fill.measure_right;
    const mark = marks();
    body.tofu = mark.tofu;
    body.cjk_gap = mark.cjk_gap;
    if (layoutReport) {
      body.layout = layoutReport;
      body.gap_ratio = layoutReport.gap_ratio;
    }
    if (!measured && box.pages > 0) {
      measured = true;
      body.sample = sample();
      if (!layoutReport) body.gap_ratio = gapRatio();
      body.plain = (document.body.innerText || '').slice(0, 24000);
    }
    if (extra) {
      Object.keys(extra).forEach(function (key) { body[key] = extra[key]; });
    }
    if (!body.kind) body.kind = "box";
    body.bold_prefixes = [];
    var probeRoot = document.getElementById("sr-bold-probes");
    if (probeRoot) body.bold_prefixes = Array.from(probeRoot.querySelectorAll(".sr-word-start")).map(function (el) { return el.textContent; });
    if (Array.isArray(window.spikeAnchors)) {
      body.anchors = [];
      window.spikeAnchors.forEach(function (item) {
        if (!item) return;
        const measured = measureScalars(item.start, item.end);
        if (!measured) return;
        body.anchors.push({
          id: item.id,
          page: measured.page,
          rects: measured.rects,
          text_right: measured.text_right
        });
      });
    }
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify(body));
  }
  function locate(offset) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const next = seen + node.textContent.length;
      if (next > offset) return { node: node, off: Math.max(0, offset - seen) };
      seen = next;
    }
    return null;
  }
  function offsetOf(node, off) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      if (walker.currentNode === node) return seen + off;
      seen += walker.currentNode.textContent.length;
    }
    return seen;
  }
  let lastPaint = null;
  function unwrapMarks() {
    document.querySelectorAll("mark.spike").forEach(function (mark) {
      const parent = mark.parentNode;
      if (!parent) return;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      parent.removeChild(mark);
      parent.normalize();
    });
  }
  function textSlices(start, end) {
    const slices = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const next = seen + node.textContent.length;
      const from = Math.max(start, seen);
      const to = Math.min(end, next);
      if (from < to) slices.push({ node: node, start: from - seen, end: to - seen });
      if (next >= end) break;
      seen = next;
    }
    return slices;
  }
  window.spikeClearPaint = function () {
    const range = lastPaint;
    unwrapMarks();
    return range;
  };
  window.spikePaint = function (start, end) {
    lastPaint = { start: start, end: end };
    unwrapMarks();
    const slices = textSlices(start, end);
    if (!slices.length) return "miss";
    const written = [];
    try {
      slices.forEach(function (slice) {
        const range = document.createRange();
        range.setStart(slice.node, slice.start);
        range.setEnd(slice.node, slice.end);
        const mark = document.createElement("mark");
        mark.className = "spike";
        range.surroundContents(mark);
        written.push(mark);
      });
    } catch (err) {
      written.forEach(function (mark) {
        const parent = mark.parentNode;
        if (!parent) return;
        while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
        parent.removeChild(mark);
      });
      return "split";
    }
    return "ok";
  };
  function ensureFindStyle() {
    if (document.getElementById("spike-find-style")) return;
    const style = document.createElement("style");
    style.id = "spike-find-style";
    style.textContent = "mark.find{background:rgba(255,214,160,0.45);color:inherit}mark.find.here{background:rgba(232,160,48,0.55);outline:1px solid rgba(184,122,40,0.9)}mark.find.overlap{background:transparent;text-decoration:underline;text-decoration-color:rgb(184,122,40);text-underline-offset:2px}";
    (document.head || document.documentElement).appendChild(style);
  }
  function unwrapFind() {
    document.querySelectorAll("mark.find").forEach(function (mark) {
      const parent = mark.parentNode;
      if (!parent) return;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      parent.removeChild(mark);
      parent.normalize();
    });
  }
  window.spikeClearFind = function () {
    unwrapFind();
  };
  window.spikeFind = function (ranges) {
    ensureFindStyle();
    unwrapFind();
    if (!ranges || !ranges.length) return "empty";
    const ordered = ranges.slice().sort(function (a, b) { return b.start - a.start; });
    ordered.forEach(function (hit) {
      const slices = textSlices(hit.start, hit.end);
      slices.forEach(function (slice) {
        const range = document.createRange();
        range.setStart(slice.node, slice.start);
        range.setEnd(slice.node, slice.end);
        const mark = document.createElement("mark");
        const inside = slice.node.parentElement && slice.node.parentElement.closest("mark.spike");
        mark.className = inside ? "find overlap" : (hit.current ? "find here" : "find");
        try { range.surroundContents(mark); } catch (err) {}
      });
    });
    return "ok";
  };
  function measureCaret() {
    const x = Math.max(24, Math.min(80, window.innerWidth * 0.2));
    const y = Math.max(48, Math.min(140, window.innerHeight * 0.18));
    const caret = document.caretRangeFromPoint(x, y) || document.caretRangeFromPoint(x, y + 40);
    if (!caret || !caret.startContainer) return null;
    const node = caret.startContainer.nodeType === 3
      ? caret.startContainer
      : (caret.startContainer.firstChild || null);
    if (!node || node.nodeType !== 3) return null;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    const off = caret.startOffset || 0;
    while (walker.nextNode()) {
      if (walker.currentNode === node) return seen + off;
      seen += walker.currentNode.textContent.length;
    }
    return null;
  }
  function heldOffset() {
    const hit = measureCaret();
    return hit == null ? 0 : hit;
  }
  function charRect(node, index) {
    const text = node.textContent || "";
    const range = document.createRange();
    range.setStart(node, index);
    range.setEnd(node, Math.min(text.length, index + 1));
    return range.getBoundingClientRect();
  }
  function liveRect(rect) {
    return !!rect && rect.width > 0 && rect.height > 0;
  }
  function intersectsColumn(rect) {
    const w = columnStride();
    const h = window.innerHeight || 0;
    return liveRect(rect) && rect.right > 0 && rect.bottom > 0 && rect.left < w && rect.top < h;
  }
  function beforeColumn(rect) {
    return liveRect(rect) && (rect.right <= 0 || rect.bottom <= 0);
  }
  function afterColumn(rect) {
    const w = columnStride();
    const h = window.innerHeight || 0;
    return liveRect(rect) && (rect.left >= w || rect.top >= h);
  }
  function firstVisibleIndex(node) {
    const text = node.textContent || "";
    const len = text.length;
    let i = 0;
    while (i < len) {
      const rect = charRect(node, i);
      if (liveRect(rect) && beforeColumn(rect)) {
        let step = 1;
        let next = i;
        while (i + step < len) {
          const ahead = charRect(node, i + step);
          if (!liveRect(ahead) || !beforeColumn(ahead)) break;
          next = i + step;
          step *= 2;
        }
        i = next + 1;
        continue;
      }
      if (liveRect(rect) && afterColumn(rect)) return null;
      if (intersectsColumn(rect) && text.charAt(i).trim()) return i;
      i++;
    }
    return null;
  }
  function columnTextOffset() {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const text = node.textContent || "";
      const at = firstVisibleIndex(node);
      if (at != null) return seen + at;
      seen += text.length;
    }
    return null;
  }
  function inFooter(el) {
    return !!(el && el.closest && el.closest('#spike-footer'));
  }
  function figureIdentity(el) {
    if (!el || !el.tagName) return "";
    const tag = String(el.tagName).toLowerCase();
    if (tag !== "img" && tag !== "svg") return "";
    if (inFooter(el)) return "";
    if (el.id) return tag + '#' + el.id;
    const list = document.querySelectorAll(tag);
    let n = 0;
    for (let i = 0; i < list.length; i++) {
      const item = list[i];
      if (inFooter(item)) continue;
      if (item === el) return tag + "@" + n;
      n++;
    }
    return "";
  }
  function columnFigure() {
    const nodes = document.querySelectorAll("img, svg");
    for (let i = 0; i < nodes.length; i++) {
      const el = nodes[i];
      if (inFooter(el)) continue;
      const rect = el.getBoundingClientRect();
      if (!intersectsColumn(rect)) continue;
      const id = figureIdentity(el);
      if (id) return id;
    }
    return "";
  }
  function findFigure(id) {
    const nodes = document.querySelectorAll("img, svg");
    for (let i = 0; i < nodes.length; i++) {
      if (figureIdentity(nodes[i]) === id) return nodes[i];
    }
    return null;
  }
  function readAnchor() {
    const caret = measureCaret();
    if (caret != null) return { hold: caret };
    const text = columnTextOffset();
    if (text != null) return { hold: text };
    const figure = columnFigure();
    if (figure) return { figure: figure };
    return { missed: true };
  }
  window.spikeHold = function (page, probe) {
    const goal = page | 0;
    const generation = probe | 0;
    const saved = root.scrollLeft;
    let read = { missed: true };
    try {
      if (goal > 0) seek((goal - 1) * columnStride());
      read = readAnchor();
    } finally {
      seek(saved);
    }
    if (read.hold != null) {
      holdGoal = 1;
      window.spikeHeld = read.hold;
      post({ hold: read.hold, measured: true, goal: goal, probe: generation });
      return read.hold;
    }
    holdGoal = 0;
    if (read.figure) {
      post({ figure: read.figure, goal: goal, probe: generation });
      return null;
    }
    post({ missed: true, goal: goal, probe: generation });
    return null;
  };
  function snapSettled() {
    const box = column();
    const page = Math.max(1, Math.min(box.pages, settled));
    seek(box.w * (page - 1));
  }
  function endFollow() {
    if (flying === "restore" || (flying === "user" && !committing)) releaseFlying();
    else if (!committing) {
      const sheet = document.getElementById("spike-leaf");
      if (sheet) sheet.remove();
    }
    followGen++;
    motion++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    committing = false;
    root.style.transform = "none";
  }
  function releaseFlying() {
    motion++;
    const leaf = document.getElementById("spike-leaf");
    if (leaf) leaf.remove();
    document.documentElement.style.transform = "none";
    if (flying === "restore" || flying === "user") snapSettled();
    busy = false;
    window.spikeBusy = false;
    flying = "";
    flyingDelta = 0;
  }
  function shiftOf(transform) {
    if (!transform || transform === "none") return null;
    const found = /translate3d\(([-0-9.]+)px/.exec(transform);
    return found ? parseFloat(found[1]) || 0 : null;
  }
  function paperShift() {
    const leaf = document.getElementById("spike-leaf");
    if (leaf && leaf.style) {
      const painted = shiftOf(leaf.style.transform);
      if (painted != null) return painted;
    }
    const finger = shiftOf(root.style.transform);
    return finger == null ? 0 : finger;
  }
  function retargetLeaf(fromPage, toIndex, gen, done) {
    const box = column();
    const fromX = paperShift();
    const width = box.w || 0;
    const toPage = toIndex + 1;
    let targetX = 0;
    if (toPage > fromPage) targetX = width;
    else if (toPage < fromPage) targetX = -width;
    motion++;
    const live = motion;
    if (window.spikeReduce || !(width > 0) || Math.abs(fromX - targetX) < 0.5) {
      const gone = document.getElementById("spike-leaf");
      if (gone) gone.remove();
      if (done) done();
      return;
    }
    let leaf = document.getElementById("spike-leaf");
    if (!leaf) {
      leaf = document.createElement("div");
      leaf.id = "spike-leaf";
      leaf.style.cssText = "position:fixed;inset:0;z-index:5;pointer-events:none;background:" + PAPER + ";will-change:transform";
      document.documentElement.appendChild(leaf);
    }
    leaf.style.transform = "translate3d(" + fromX + "px,0,0)";
    root.style.transform = "none";
    const t0 = performance.now();
    function frame(t) {
      if (live !== motion || gen !== followGen) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      leaf.style.transform = "translate3d(" + (fromX + (targetX - fromX) * eased) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (live !== motion || gen !== followGen) return;
      if (done) done();
      leaf.remove();
    }
    requestAnimationFrame(frame);
  }
  function revealAt(offset, gen, ease) {
    if (gen !== followGen) return;
    requestAnimationFrame(function () {
      if (gen !== followGen) return;
      requestAnimationFrame(function () {
        if (gen !== followGen) return;
        const found = locate(offset);
        if (!found) {
          holdGoal = 0;
          const sheet = document.getElementById("spike-leaf");
          if (sheet) sheet.remove();
          post({ pinned: offset, missed: true });
          return;
        }
        const prevScroll = root.scrollLeft || 0;
        const prev = root.style.transform;
        root.style.transform = 'none';
        root.scrollLeft = 0;
        const range = document.createRange();
        range.setStart(found.node, found.off);
        range.setEnd(found.node, Math.min(found.node.textContent.length, found.off + 1));
        const rect = range.getBoundingClientRect();
        const w = columnStride();
        const index = Math.max(0, Math.floor((rect.left + 8) / w));
        root.scrollLeft = prevScroll;
        root.style.transform = prev;
        if (gen !== followGen) return;
        const fromPage = column().page;
        const landed = { pinned: offset };
        if (holdGoal) landed.kind = "anchor";
        holdGoal = 0;
        if (ease) {
          retargetLeaf(fromPage, index, gen, function () {
            seek(index * w);
            settled = column().page;
            measured = false;
            post(landed);
          });
          return;
        }
        seek(index * w);
        settled = column().page;
        measured = false;
        post(landed);
      });
    });
  }
  window.spikeLoad = function (load) {
    window.__spikeLoad = load | 0;
    pageLoad = window.__spikeLoad;
  };
  window.spikeHoldLeaf = function () {
    if (committing || queuedToken) {
      var token = commitToken;
      var waiting = queuedToken;
      commitToken = 0;
      if (token) post({ swipe: token, dropped: true });
      if (waiting) post({ swipe: waiting, dropped: true });
    }
    motion++;
    followGen++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    window.spikeBusy = false;
    committing = false;
  };
  window.spikeReveal = function (offset, ease) {
    if (!ease || window.spikeReduce) {
      endFollow();
      const gen = followGen;
      if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
        window.spikeJustify.whenVisibleCommitted().then(function () {
          if (gen !== followGen) return;
          revealAt(offset, gen);
        });
      } else {
        revealAt(offset, gen);
      }
      return;
    }
    motion++;
    followGen++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    window.spikeBusy = false;
    committing = false;
    const gen = followGen;
    if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
      window.spikeJustify.whenVisibleCommitted().then(function () {
        if (gen !== followGen) return;
        revealAt(offset, gen, true);
      });
    } else {
      revealAt(offset, gen, true);
    }
  };
  window.spikeAlign = function (id) {
    endFollow();
    const gen = followGen;
    const run = function () {
      if (gen !== followGen) return;
      requestAnimationFrame(function () {
        if (gen !== followGen) return;
        requestAnimationFrame(function () {
          if (gen !== followGen) return;
          const el = findFigure(id);
          if (!el) {
            post({ missed: true, figure: id });
            return;
          }
          const rect = el.getBoundingClientRect();
          const w = columnStride();
          const abs = rect.left + (root.scrollLeft || 0);
          const index = Math.max(0, Math.floor((abs + 8) / w));
          if (gen !== followGen) return;
          seek(index * w);
          settled = column().page;
          post({ figure: id });
        });
      });
    };
    if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
      window.spikeJustify.whenVisibleCommitted().then(function () {
        if (gen !== followGen) return;
        run();
      });
    } else {
      run();
    }
  };
  function settle(frames, token, source) {
    document.documentElement.style.transform = "none";
    const leaf = document.getElementById("spike-leaf");
    if (leaf) leaf.remove();
    const extra = token ? { frames: frames, swipe: token } : { frames: frames };
    if (token) source = "user";
    if (source === "restore") extra.chase = true;
    else if (!token) extra.kind = "turn";
    if (source !== "restore") pendingUser = true;
    settled = column().page;
    post(extra);
    busy = false;
    window.spikeBusy = false;
    const next = queued;
    const nextToken = queuedToken;
    const nextSource = queuedSource;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    if (next) begin(next, nextToken, nextSource);
  }
  window.spikeTurn = function (delta, source, target, ack, load) {
    // A commit glide is the turn that was already decided. Bumping the
    // generation here kills the only callback that clears `busy` and runs
    // the queued key, so the page stops accepting turns. A return glide has
    // not committed, and a key cancels it. The key takes the one queue slot,
    // so a swipe token waiting in that slot is retired. A restore never
    // takes that slot: the reader's turn already owns it. A reader turn
    // takes an unfinished restore's column instead of waiting for it.
    if (source !== "restore") source = "user";
    if (source === "restore" && (load | 0) !== pageLoad) return "no";
    if (source === "restore" && pendingUser && (ack | 0) !== 1) return "no";
    if ((ack | 0) === 1) pendingUser = false;
    if (source === "restore" && !((target | 0) > column().page)) return "no";
    if (source !== "restore" && busy && !committing && flying === "restore") releaseFlying();
    if (!committing && source !== "restore") {
      followGen++;
      followX = 0;
      root.style.transform = "none";
    }
    if (source !== "restore" && queuedToken) {
      var dropped = queuedToken;
      queuedToken = 0;
      queuedSource = "";
      post({ swipe: dropped, dropped: true });
    }
    delta = delta < 0 ? -1 : 1;
    if (busy) {
      if (source === "restore") return "no";
      queued = delta;
      queuedSource = "user";
      return "queued";
    }
    begin(delta, 0, source);
    return "ok";
  };
  function begin(delta, token, source) {
    if (source !== "restore") source = "user";
    const box = column();
    const target = box.page + delta;
    if (target < 1 || target > box.pages) {
      flying = "";
      flyingDelta = 0;
      if (source === "restore") post({ frames: [], chase: true });
      else {
        pendingUser = true;
        post({ kind: "turn", edge: delta < 0 ? "prev" : "next", frames: [], sentence: 0 });
        easeOut(delta);
      }
      return;
    }
    followGen++;
    flying = source;
    flyingDelta = delta;
    window.spikeBusy = true;
    window.spikeCover = box.w * (target - 1);
    if (justifyReady && window.spikeJustify) window.spikeJustify.onPageBoxChanged();
    window.spikeCover = null;
    busy = true;
    slide(box, delta, token || 0, source);
  }
  function slide(box, delta, token, source) {
    seek(box.w * (box.page + delta - 1));
    const previous = document.getElementById("spike-leaf");
    if (previous) previous.remove();
    motion++;
    const live = motion;
    const leaf = document.createElement("div");
    leaf.id = "spike-leaf";
    leaf.style.cssText = "position:fixed;inset:0;z-index:5;pointer-events:none;background:" + PAPER + ";will-change:transform";
    document.documentElement.appendChild(leaf);
    const frames = [];
    let last = 0;
    const t0 = performance.now();
    function frame(t) {
      if (live !== motion) return;
      if (last) frames.push(t - last);
      last = t;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      leaf.style.transform = "translate3d(" + (delta * eased * box.w) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (live !== motion) return;
      settle(frames, token || 0, source);
    }
    requestAnimationFrame(frame);
  }
  function scalarsUntil(utf16) {
    const body = document.body.textContent || "";
    const stop = Math.max(0, Math.min(utf16 | 0, body.length));
    let scalars = 0;
    for (let i = 0; i < stop; i++) {
      const code = body.charCodeAt(i);
      if (code >= 0xD800 && code <= 0xDBFF && i + 1 < body.length) {
        const next = body.charCodeAt(i + 1);
        if (next >= 0xDC00 && next <= 0xDFFF) i++;
      }
      scalars++;
    }
    return scalars;
  }
  function selectionBoxes(range) {
    const list = range.getClientRects();
    const rects = [];
    for (let i = 0; i < list.length; i++) {
      const rect = list[i];
      if (!intersectsColumn(rect)) continue;
      rects.push({ x: rect.left, y: rect.top, w: rect.width, h: rect.height });
    }
    if (!rects.length) return null;
    rects.sort(function (a, b) { return a.y - b.y || a.x - b.x; });
    const line = rects[0];
    const slack = Math.max(line.h, 1);
    let right = line.x + line.w;
    const y = line.y + line.h * 0.5;
    const stride = columnStride();
    const step = Math.max(4, line.h * 0.5);
    for (let x = line.x + line.w; x < stride; x += step) {
      const caret = document.caretRangeFromPoint(x, y);
      if (!caret || !caret.startContainer || caret.startContainer.nodeType !== 3) continue;
      const len = (caret.startContainer.textContent || "").length;
      const at = Math.min(caret.startOffset || 0, Math.max(0, len - 1));
      const hit = charRect(caret.startContainer, at);
      if (!liveRect(hit) || !intersectsColumn(hit)) continue;
      if (Math.abs(hit.top - line.y) > slack) continue;
      if (hit.right > right) right = hit.right;
    }
    return { rects: rects, text_right: right };
  }
  function utf16Until(scalars) {
    const body = document.body.textContent || "";
    let seen = 0;
    let i = 0;
    const stop = Math.max(0, scalars | 0);
    while (i < body.length && seen < stop) {
      const code = body.charCodeAt(i);
      if (code >= 0xD800 && code <= 0xDBFF && i + 1 < body.length) {
        const next = body.charCodeAt(i + 1);
        if (next >= 0xDC00 && next <= 0xDFFF) i++;
      }
      i++;
      seen++;
    }
    return i;
  }
  function locateEnd(offset) {
    const hit = locate(offset);
    if (hit) return hit;
    const body = document.body.textContent || "";
    if (offset !== body.length) return null;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let last = null;
    while (walker.nextNode()) last = walker.currentNode;
    if (!last) return null;
    return { node: last, off: (last.textContent || "").length };
  }
  function measureScalars(start, end) {
    const lo = utf16Until(start);
    const hi = utf16Until(end);
    if (hi <= lo) return null;
    const a = locateEnd(lo);
    const b = locateEnd(hi);
    if (!a || !b) return null;
    const range = document.createRange();
    range.setStart(a.node, a.off);
    range.setEnd(b.node, b.off);
    const boxes = selectionBoxes(range);
    if (!boxes) return null;
    return { page: column().page, rects: boxes.rects, text_right: boxes.text_right };
  }
  window.spikeMeasure = measureScalars;
  window.spikeReport = function () { post(); };
  document.addEventListener("mouseup", function () {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
    const range = sel.getRangeAt(0);
    if (!range.startContainer || range.startContainer.nodeType !== 3) return;
    if (!range.endContainer || range.endContainer.nodeType !== 3) return;
    const start = offsetOf(range.startContainer, range.startOffset || 0);
    const end = offsetOf(range.endContainer, range.endOffset || 0);
    const lo = Math.min(start, end);
    const hi = Math.max(start, end);
    const text = (document.body.textContent || "").slice(lo, hi);
    if (!text.trim()) return;
    const boxes = selectionBoxes(range);
    if (!boxes) return;
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify({
      kind: "selection",
      start: start,
      end: end,
      scalar_start: scalarsUntil(lo),
      scalar_end: scalarsUntil(hi),
      text: text,
      rects: boxes.rects,
      text_right: boxes.text_right,
      page: column().page
    }));
  }, true);
  window.spikeSeekLast = function (arrival) {
    const w = pageWidth();
    const pages = Math.max(1, Math.round(Math.max(root.scrollWidth, w) / w));
    seek((pages - 1) * w);
    settled = column().page;
    post(arrival ? { kind: "turn", arrived: true } : { kind: "seek" });
  };
  window.spikeSeekPage = function (page) {
    const token = commitToken || queuedToken;
    commitToken = 0;
    endFollow();
    const leaf = document.getElementById("spike-leaf");
    if (leaf) leaf.remove();
    document.documentElement.style.transform = "none";
    window.spikeBusy = false;
    if (token) post({ swipe: token, dropped: true });
    const w = pageWidth();
    const pages = Math.max(1, Math.round(Math.max(root.scrollWidth, w) / w));
    const goal = Math.max(1, Math.min(pages, page | 0));
    seek((goal - 1) * w);
    settled = column().page;
    post({ kind: "turn", arrived: true });
  };
  let edgeX = 0;
  let edgeY = 0;
  let edgeDrag = false;
  window.addEventListener("mousedown", function (event) {
    if (event.button !== 0) return;
    edgeX = event.clientX;
    edgeY = event.clientY;
    edgeDrag = false;
  }, true);
  window.addEventListener("mousemove", function (event) {
    if (event.buttons !== 1) return;
    if (Math.abs(event.clientX - edgeX) >= __SLOP__ || Math.abs(event.clientY - edgeY) >= __SLOP__) edgeDrag = true;
  }, true);
  function decodeHref(raw) {
    try { return decodeURIComponent(String(raw)); } catch (e) { return null; }
  }
  function samePath(path, here) {
    const stack = path.charAt(0) === '/' ? [] : here.split('/').slice(0, -1);
    const parts = path.split('/');
    for (let i = 0; i < parts.length; i++) {
      const seg = parts[i];
      if (!seg || seg === '.') continue;
      if (seg === '..') {
        if (!stack.length) return false;
        stack.pop();
        continue;
      }
      if (seg.indexOf(':') >= 0) return false;
      stack.push(seg);
    }
    if (!stack.length) return false;
    const joined = stack[0] === '' ? stack.join('/') : '/' + stack.join('/');
    const norm = here.charAt(0) === '/' ? here : '/' + here;
    return joined === norm;
  }
  function linkInDocument(raw) {
    const decoded = decodeHref(raw);
    if (decoded == null) return false;
    const hash = decoded.indexOf('#');
    const path = (hash < 0 ? decoded : decoded.slice(0, hash)).trim();
    if (!path) return true;
    if (/^[a-z][a-z0-9+.-]*:/i.test(path)) return false;
    if (path.indexOf('?') >= 0 || path.indexOf('\\') >= 0) return false;
    const loc = (document.location && document.location.pathname) || '';
    const here = decodeHref(loc);
    if (here == null) return false;
    return samePath(path, here);
  }
  function styleHides(node) {
    let el = node && node.parentElement;
    while (el) {
      const style = window.getComputedStyle(el);
      if (style && (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse')) return true;
      el = el.parentElement;
    }
    return false;
  }
  function liveChar(node) {
    if (!node || node.nodeType !== 3) return null;
    if (styleHides(node)) return null;
    const text = node.textContent || '';
    for (let i = 0; i < text.length; i++) {
      if (!text.charAt(i).trim()) continue;
      if (!liveRect(charRect(node, i))) continue;
      return offsetOf(node, i);
    }
    return null;
  }
  function textOffsetIn(el) {
    if (!el) return null;
    const inside = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let saw = false;
    while (inside.nextNode()) {
      saw = true;
      const at = liveChar(inside.currentNode);
      if (at != null) return at;
    }
    if (saw) return null;
    const all = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (all.nextNode()) {
      const node = all.currentNode;
      if (!(el.compareDocumentPosition && (el.compareDocumentPosition(node) & 4))) continue;
      const at = liveChar(node);
      if (at != null) return at;
    }
    return null;
  }
  function fragmentElement(id) {
    if (!id || !document.getElementById) return null;
    const byId = document.getElementById(id);
    if (byId) return byId;
    const byName = document.getElementsByName;
    if (typeof byName !== "function") return null;
    const named = byName.call(document, id);
    if (!named || !named.length) return null;
    return named[0];
  }
  function followLink(event) {
    const node = event.target;
    if (!node || !node.closest) return false;
    const a = node.closest("a[href]");
    if (!a || !a.getAttribute) return false;
    const raw = a.getAttribute("href") || "";
    if (!raw) return false;
    if (event.preventDefault) event.preventDefault();
    let measured = false;
    let offset = 0;
    const decoded = decodeHref(raw);
    const lookup = decoded == null ? '' : decoded;
    const hash = lookup.indexOf('#');
    const fragment = hash < 0 ? '' : lookup.slice(hash + 1);
    if (fragment && linkInDocument(raw)) {
      const at = textOffsetIn(fragmentElement(fragment));
      if (at == null) {
        post({ kind: "link", raw: raw, load: pageLoad, measured: false });
        return true;
      }
      measured = true;
      offset = at;
    }
    post({ kind: "link", raw: raw, load: pageLoad, offset: offset, measured: measured });
    return true;
  }
  window.addEventListener("click", function (event) {
    if (event.button !== 0) return;
    if (window.__spikeEase) return;
    const dragged = edgeDrag;
    edgeDrag = false;
    if (dragged) return;
    if (followLink(event)) return;
    const bar = document.getElementById('spike-footer');
    if (bar) {
      const box = bar.getBoundingClientRect();
      if (event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom) return;
    }
    const w = window.innerWidth;
    if (!(w > 0)) return;
    const band = w * __EDGE__;
    let delta = 0;
    if (event.clientX < band) delta = -1;
    else if (event.clientX > w - band) delta = 1;
    else return;
    event.preventDefault();
    window.spikeTurn(delta);
  }, true);
  window.addEventListener("keydown", function (event) {
    var delta = 0;
    if (event.key === "ArrowRight" || (event.key === " " && !event.shiftKey)) delta = 1;
    else if (event.key === "ArrowLeft" || (event.key === " " && event.shiftKey)) delta = -1;
    else return;
    event.preventDefault();
    window.spikeTurn(delta);
  }, true);
  window.spikeFollowDrop = function (load) {
    if ((load | 0) !== pageLoad) return;
    if (committing || queuedToken) {
      const token = commitToken;
      const queued = queuedToken;
      commitToken = 0;
      endFollow();
      if (token) post({ swipe: token, dropped: true });
      if (queued) post({ swipe: queued, dropped: true });
      return;
    }
    endFollow();
  };
  window.spikeEase = function (on) {
    window.__spikeEase = on ? 1 : 0;
    if (on && !easeCut) {
      easeCut = 1;
      endFollow();
    }
  };
  window.spikeFollow = function (offset) {
    if (window.__spikeEase) {
      if (!easeCut) {
        easeCut = 1;
        endFollow();
      }
      return;
    }
    easeCut = 0;
    if (busy) return;
    followGen++;
    const w = pageWidth();
    const box = column();
    let x = offset;
    if (box.page <= 1 && x < 0) x = 0;
    if (box.page >= box.pages && x > 0) x = 0;
    if (w > 0 && x > w) x = w;
    if (w > 0 && x < -w) x = -w;
    followX = x;
    root.style.transform = x ? "translate3d(" + (-x) + "px,0,0)" : "none";
  };
  // This document's column. The stored sentence does not choose the ease.
  function easeOut(delta) {
    const gen = followGen;
    const load = pageLoad;
    const box = column();
    const amp = Math.min(24, box.w * 0.06);
    const sign = delta < 0 ? 1 : -1;
    const t0 = performance.now();
    function frame(t) {
      if (gen !== followGen || load !== (window.__spikeLoad | 0)) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const travel = Math.round(Math.sin(Math.PI * u) * amp);
      root.style.transform = travel ? "translate3d(" + (sign * travel) + "px,0,0)" : "none";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (gen !== followGen || load !== (window.__spikeLoad | 0)) return;
      root.style.transform = "none";
    }
    requestAnimationFrame(frame);
  }
  function glide(from, to, done) {
    const gen = followGen;
    const t0 = performance.now();
    function frame(t) {
      if (gen !== followGen) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      const x = from + (to - from) * eased;
      root.style.transform = "translate3d(" + (-x) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (gen !== followGen || window.__spikeEase || easeCut) return;
      done();
    }
    requestAnimationFrame(frame);
  }
  window.spikeFollowEnd = function (delta, token, adjacent) {
    if (window.__spikeEase || easeCut) {
      if (!easeCut) {
        easeCut = 1;
        endFollow();
      }
      return "no";
    }
    if (busy && !committing && flying === "restore") releaseFlying();
    if (busy) {
      // A key slide is not a commit. Drop the follow paint and let that slide
      // finish. A commit glide is the turn already decided: cancelling its
      // frame leaves `busy` set. A second lift queues one page and keeps that
      // token for the queued page. A cancel does not.
      if (!committing) {
        followGen++;
        followX = 0;
        root.style.transform = "none";
        return "no";
      }
      if (delta) {
        queued = delta < 0 ? -1 : 1;
        queuedToken = token || 0;
        queuedSource = "user";
        return "queued";
      }
      return "no";
    }
    const from = followX;
    const w = pageWidth();
    const box = column();
    const blocked = !delta || (delta > 0 && box.page >= box.pages) || (delta < 0 && box.page <= 1);
    if (blocked) {
      if (delta && adjacent) post({ kind: "turn", edge: delta < 0 ? "prev" : "next", frames: [], sentence: 0 });
      if (delta && from === 0) {
        followGen++;
        easeOut(delta < 0 ? -1 : 1);
        return "no";
      }
      glide(from, 0, function () {
        followX = 0;
        root.style.transform = "none";
      });
      return "no";
    }
    const step = delta > 0 ? 1 : -1;
    committing = true;
    commitToken = token || 0;
    busy = true;
    glide(from, step > 0 ? w : -w, function () {
      commitToken = 0;
      pendingUser = true;
      committing = false;
      followX = 0;
      root.style.transform = "none";
      seek(box.w * (box.page + step - 1));
      settled = column().page;
      post(token ? { swipe: token } : null);
      busy = false;
      const next = queued;
      const nextToken = queuedToken;
      const nextSource = queuedSource;
      queued = 0;
      queuedToken = 0;
      queuedSource = "";
      flying = "";
      flyingDelta = 0;
      if (next) begin(next, nextToken, nextSource);
    });
    return "glide";
  };
  if (window.spikeJustify) {
    window.spikeJustify.install({
      onReport: function (report) {
        layoutReport = report;
        post();
      }
    });
    justifyReady = true;
    window.spikeJustify.onPageBoxChanged();
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(function () {
      measured = false;
      layoutGen++;
      if (window.spikeJustify) window.spikeJustify.onPageBoxChanged();
      post();
    });
  }
  function postFragment(waited) {
    const stored = String(window.__spikeFragment);
    const id = decodeHref(stored);
    const el = id == null ? null : fragmentElement(id);
    const at = el ? textOffsetIn(el) : null;
    if (el && at == null && !waited) {
      requestAnimationFrame(function () { postFragment(true); });
      return;
    }
    post({ kind: "link", raw: '#' + (id == null ? stored : id), load: pageLoad, offset: at == null ? 0 : at, measured: at != null, auto: true });
  }
  if (window.__spikeFragment) postFragment(false);
  requestAnimationFrame(function () { post(); });
})();
