const FRAMES = {
  mock: { w: 1440, h: 900, label: "1440×900" },
  read: { w: 1100, h: 760, label: "1100×760 reading" },
  min: { w: 578, h: 528, label: "578×528" },
};

const OPTIONS = {
  a: {
    label: "A",
    left: ["bookmark", "note"],
    right: ["search", "bookmark-plus"],
    scrub: "pill",
    trade: "A keeps the four leftover glyphs in two pairs, and a 36×4 pill in the footer’s empty 8px strip. The pill fades with the title. Below 818 the right pair moves left, and any glyph that would meet the title is left off.",
  },
  b: {
    label: "B",
    left: [],
    right: ["bookmark", "search", "bookmark-plus", "note"],
    scrub: "track",
    trade: "B puts every leftover glyph in one cluster before the immersive button, and a 2px track between the footer strings. The track stays with the footer. Below 818 the cluster moves left of the covering margin.",
  },
  c: {
    label: "C",
    left: [],
    right: ["search", "bookmark"],
    scrub: "measure",
    trade: "C keeps search and bookmark only. Add-bookmark and notes stay off this row. The scrubber is a 2px track on the text measure, 10px above the page bottom, and it stays with the footer.",
  },
};

const GLYPH = {
  list: '<circle cx="2.75" cy="3.75" r="0.825" fill="currentColor" stroke="none"/><circle cx="2.75" cy="8" r="0.825" fill="currentColor" stroke="none"/><circle cx="2.75" cy="12.25" r="0.825" fill="currentColor" stroke="none"/><line x1="6" y1="3.75" x2="13.25" y2="3.75"/><line x1="6" y1="8" x2="13.25" y2="8"/><line x1="6" y1="12.25" x2="13.25" y2="12.25"/>',
  bookmark: '<path d="M5.75 2.25 L10.25 2.25 C11.355 2.25 12.25 3.145 12.25 4.25 L12.25 13.75 L8 10.5 L3.75 13.75 L3.75 4.25 C3.75 3.145 4.645 2.25 5.75 2.25 Z"/>',
  "bookmark-solid": '<path d="M5.75 2.25 L10.25 2.25 C11.355 2.25 12.25 3.145 12.25 4.25 L12.25 13.75 L8 10.5 L3.75 13.75 L3.75 4.25 C3.75 3.145 4.645 2.25 5.75 2.25 Z" fill="currentColor"/>',
  search: '<circle cx="7" cy="7" r="4.75"/><line x1="10.5" y1="10.5" x2="13.75" y2="13.75"/>',
  "bookmark-plus": '<path d="M10 7.25 L10 4.25 C10 3.145 9.105 2.25 8 2.25 L4.5 2.25 C3.395 2.25 2.5 3.145 2.5 4.25 L2.5 13.75 L6.25 10.75"/><line x1="11.75" y1="9.75" x2="11.75" y2="13.75"/><line x1="9.75" y1="11.75" x2="13.75" y2="11.75"/>',
  note: '<path d="M4.5 2.5 L11.5 2.5 C12.605 2.5 13.5 3.395 13.5 4.5 L13.5 9.5 L9.5 13.5 L4.5 13.5 C3.395 13.5 2.5 12.605 2.5 11.5 L2.5 4.5 C2.5 3.395 3.395 2.5 4.5 2.5 Z"/><path d="M13.5 9.5 L10.3 9.5 C9.858 9.5 9.5 9.858 9.5 10.3 L9.5 13.5"/>',
  maximize: '<path d="M2.25 6 L2.25 3.25 C2.25 2.698 2.698 2.25 3.25 2.25 L6 2.25"/><path d="M10 2.25 L12.75 2.25 C13.302 2.25 13.75 2.698 13.75 3.25 L13.75 6"/><path d="M13.75 10 L13.75 12.75 C13.75 13.302 13.302 13.75 12.75 13.75 L10 13.75"/><path d="M6 13.75 L3.25 13.75 C2.698 13.75 2.25 13.302 2.25 12.75 L2.25 10"/>',
  "sidebar-right": '<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="2"/><line x1="10" y1="2.75" x2="10" y2="13.25"/>',
};

const LABEL = {
  list: "目录",
  bookmark: "书签",
  search: "搜索",
  "bookmark-plus": "添加书签",
  note: "笔记",
  maximize: "沉浸",
  "sidebar-right": "笔记栏",
};

const HIT = 28;
const PAGES = 86;
let progress = 11 / (PAGES - 1);
let solid = false;

const params = new URLSearchParams(location.search);
let option = OPTIONS[params.get("shot")] ? params.get("shot") : "a";
let frameKey = FRAMES[params.get("frame")] ? params.get("frame") : "mock";
let chromeOn = params.get("chrome") !== "rest";

if (params.get("shot")) document.body.classList.add("shot");

function svg(name) {
  const draw = name === "bookmark" && solid ? GLYPH["bookmark-solid"] : GLYPH[name];
  return `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${draw}</svg>`;
}

function hit(name, cls) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `hit ${cls}`;
  button.dataset.icon = name;
  button.setAttribute("aria-label", LABEL[name] || name);
  button.innerHTML = svg(name);
  return button;
}

const stage = document.getElementById("stage");
const win = document.createElement("div");
win.className = "win";
stage.appendChild(win);

const card = document.createElement("div");
card.className = "card";
const page = document.createElement("div");
page.className = "page";
page.innerHTML = `
  <div class="prose">
    <h2>范愛農</h2>
    <p>在東京的客店裡，我們大抵一起來就看報。學生所看的多是《朝日新聞》和《讀賣新聞》。</p>
    <p id="anchor">一天早晨，辟頭就看見一條從中國來的電報。大家一怔之後，便容光煥發地互相告語。這是徐錫麟。</p>
  </div>
  <div class="footer"><div class="row"><span class="num"></span><span class="rest"></span></div></div>
  <div class="scrubber" tabindex="0" role="slider" aria-valuemin="1" aria-valuemax="86"></div>
`;
card.appendChild(page);
win.appendChild(card);

const margin = document.createElement("aside");
margin.className = "margin";
const note = document.createElement("div");
note.className = "note";
note.innerHTML = "<b>你</b><span>徐錫麟這一段，對一下後文。</span>";
margin.appendChild(note);
win.appendChild(margin);

const lights = document.createElement("div");
lights.className = "lights fade";
lights.innerHTML = '<i class="light close"></i><i class="light min"></i><i class="light zoom"></i>';
win.appendChild(lights);

const list = hit("list", "book fade");
win.appendChild(list);
const immersive = hit("maximize", "small");
win.appendChild(immersive);
const toggle = hit("sidebar-right", "book");
win.appendChild(toggle);

const title = document.createElement("div");
title.className = "title fade";
title.textContent = "朝花夕拾";
win.appendChild(title);

const scrubber = page.querySelector(".scrubber");
const num = page.querySelector(".num");
const rest = page.querySelector(".rest");

function fitPage(boxW, boxH) {
  const ratio = 129 / 198;
  const w = boxW / boxH > ratio ? boxH * ratio : boxW;
  const h = boxW / boxH > ratio ? boxH : boxW / ratio;
  return { x: (boxW - w) / 2, y: (boxH - h) / 2, w, h };
}

function placeHits(names, x, fade) {
  const buttons = [];
  names.forEach((name, index) => {
    const button = hit(name, "book fade");
    if (!fade) button.classList.remove("fade");
    button.style.left = `${x + index * (HIT + 6)}px`;
    win.appendChild(button);
    buttons.push(button);
  });
  return buttons;
}

function clearExtras() {
  win.querySelectorAll(".extra").forEach((node) => node.remove());
}

function layout() {
  const frame = FRAMES[frameKey];
  const spec = OPTIONS[option];
  win.classList.toggle("rest", !chromeOn);
  win.style.width = `${frame.w}px`;
  win.style.height = `${frame.h}px`;
  const column = frame.w >= 818;
  const cardW = frame.w - 12 - (column ? 240 : 0);
  const cardH = frame.h - 12;
  card.style.left = "6px";
  card.style.top = "6px";
  card.style.width = `${cardW}px`;
  card.style.height = `${cardH}px`;
  const fitted = fitPage(cardW, cardH);
  page.style.left = `${fitted.x}px`;
  page.style.top = `${fitted.y}px`;
  page.style.width = `${fitted.w}px`;
  page.style.height = `${fitted.h}px`;

  const drawerLeft = frame.w - 240;
  margin.style.display = "block";
  margin.style.left = `${column ? frame.w - 240 : drawerLeft}px`;
  margin.style.width = "240px";

  const zoomRight = 12 + 12 * 3 + 8 * 2;
  list.style.left = `${zoomRight + 26}px`;
  const toggleLeft = frame.w - 16 - HIT;
  immersive.style.left = `${toggleLeft - 6 - HIT}px`;
  toggle.style.left = `${toggleLeft}px`;

  clearExtras();
  const visibleRight = column ? frame.w : drawerLeft;
  const rightLimit = Math.min(toggleLeft - 6 - HIT, visibleRight) - 12;
  const titleWidth = title.scrollWidth;
  const titleBox = { x: (frame.w - titleWidth) / 2, w: titleWidth };

  let right = spec.right.slice();
  let left = spec.left.slice();
  const rightWidth = right.length ? right.length * HIT + (right.length - 1) * 6 : 0;
  let rightX = rightLimit - rightWidth;
  const leftStart = zoomRight + 26 + HIT + 8;
  const leftWidth = left.length ? left.length * HIT + (left.length - 1) * 6 : 0;
  const hitsTitle = (x, count) => {
    if (!count) return false;
    const box = { x, w: count * HIT + (count - 1) * 6 };
    return box.x < titleBox.x + titleBox.w + 12 && titleBox.x < box.x + box.w + 12;
  };
  if (hitsTitle(rightX, right.length) || rightX < leftStart + leftWidth + 12) {
    left = left.concat(right);
    right = [];
    rightX = 0;
  }
  let shownLeft = left.length;
  while (shownLeft > 0 && hitsTitle(leftStart, shownLeft)) shownLeft -= 1;
  const leftButtons = placeHits(left.slice(0, shownLeft), leftStart, true);
  const rightButtons = placeHits(right, rightX, true);
  leftButtons.concat(rightButtons).forEach((button) => button.classList.add("extra"));

  const titleLeft = leftStart + (shownLeft ? shownLeft * HIT + (shownLeft - 1) * 6 + 12 : 0);
  const titleRight = right.length ? rightX - 12 : visibleRight - 12;
  const max = Math.max(40, titleRight - titleLeft);
  const used = Math.min(titleWidth, max);
  title.style.width = `${used}px`;
  title.style.left = `${(frame.w - used) / 2}px`;

  const pageLeft = 6 + fitted.x;
  const pageRight = pageLeft + fitted.w;
  const cover = column ? pageRight : Math.min(pageRight, drawerLeft);
  paintFooter(pageLeft, cover);
  placeNote();
  paintScrubber(spec.scrub, pageLeft, cover);
  if (document.body.classList.contains("shot") && window.audit) {
    document.documentElement.dataset.audit = window.audit().join(" | ") || "ok";
  }
}

function paintFooter() {
  const current = Math.round(progress * (PAGES - 1)) + 1;
  const left = PAGES - current;
  num.textContent = `${current}/${PAGES}页`;
  rest.textContent = `本章还剩${left}页`;
  scrubber.setAttribute("aria-valuenow", String(current));
  scrubber.setAttribute("aria-label", `${current}/${PAGES}页`);
}

function placeNote() {
  const anchor = page.querySelector("#anchor");
  const line = anchor.getBoundingClientRect().top - margin.getBoundingClientRect().top;
  note.style.top = `${Math.max(56, line)}px`;
}

function paintScrubber(kind, pageLeft, cover) {
  scrubber.className = "scrubber";
  scrubber.innerHTML = "";
  const pageBox = page.getBoundingClientRect();
  const localCover = cover - pageLeft;
  if (kind === "pill") {
    scrubber.classList.add("pill", "with-chrome", "fade");
    const travel = Math.max(0, localCover - 36);
    scrubber.style.left = `${progress * travel}px`;
    scrubber.style.top = `${pageBox.height - 6}px`;
    scrubber.style.width = "36px";
  } else if (kind === "track") {
    const numBox = num.getBoundingClientRect();
    const restBox = rest.getBoundingClientRect();
    const start = numBox.right + 12 - pageBox.left;
    const end = Math.min(restBox.left - 12, cover) - pageBox.left;
    const track = Math.max(0, end - start);
    scrubber.classList.add("track");
    scrubber.style.left = `${start}px`;
    scrubber.style.top = `${numBox.top - pageBox.top + numBox.height / 2 - 1}px`;
    scrubber.style.width = `${track}px`;
    const thumb = document.createElement("i");
    thumb.className = "thumb";
    thumb.style.left = `${progress * Math.max(0, track - 8)}px`;
    scrubber.appendChild(thumb);
  } else {
    const row = page.querySelector(".footer .row");
    const rowBox = row.getBoundingClientRect();
    const start = rowBox.left - pageBox.left;
    const end = Math.min(rowBox.right, cover) - pageBox.left;
    const track = Math.max(0, end - start);
    scrubber.classList.add("measure");
    scrubber.style.left = `${start}px`;
    scrubber.style.top = `${pageBox.height - 10}px`;
    scrubber.style.width = `${track}px`;
    const thumb = document.createElement("i");
    thumb.className = "thumb";
    thumb.style.left = `${progress * Math.max(0, track - 12)}px`;
    scrubber.appendChild(thumb);
  }
}

function pointerProgress(event) {
  const box = scrubber.getBoundingClientRect();
  if (box.width <= 0) return progress;
  const next = (event.clientX - box.left) / box.width;
  return Math.min(1, Math.max(0, next));
}

scrubber.addEventListener("pointerdown", (event) => {
  scrubber.setPointerCapture(event.pointerId);
  progress = pointerProgress(event);
  layout();
});
scrubber.addEventListener("pointermove", (event) => {
  if (!scrubber.hasPointerCapture(event.pointerId)) return;
  progress = pointerProgress(event);
  layout();
});
scrubber.addEventListener("keydown", (event) => {
  if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
  event.preventDefault();
  const step = event.key === "ArrowRight" ? 1 : -1;
  const current = Math.round(progress * (PAGES - 1)) + 1;
  const next = Math.min(PAGES, Math.max(1, current + step));
  progress = (next - 1) / (PAGES - 1);
  layout();
});

function buttonRow(host, items, current, onPick) {
  host.innerHTML = "";
  items.forEach((item) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = item.id === current ? "pick on" : "pick";
    button.textContent = item.label;
    button.addEventListener("click", () => onPick(item.id));
    host.appendChild(button);
  });
}

function renderChrome() {
  const options = document.getElementById("options");
  const frames = document.getElementById("frames");
  const states = document.getElementById("states");
  if (!options) return;
  buttonRow(options, Object.entries(OPTIONS).map(([id, spec]) => ({ id, label: spec.label })), option, (id) => {
    option = id;
    renderChrome();
  });
  buttonRow(frames, Object.entries(FRAMES).map(([id, spec]) => ({ id, label: spec.label })), frameKey, (id) => {
    frameKey = id;
    renderChrome();
  });
  buttonRow(states, [
    { id: "shown", label: "Pointer at the top" },
    { id: "rest", label: "Pointer away" },
    { id: "solid", label: solid ? "Bookmark solid" : "Bookmark outline" },
  ], chromeOn ? "shown" : "rest", (id) => {
    if (id === "solid") solid = !solid;
    else chromeOn = id === "shown";
    renderChrome();
  });
  document.getElementById("trade").textContent = OPTIONS[option].trade;
  layout();
}

window.addEventListener("keydown", (event) => {
  if (event.target === scrubber) return;
  if (event.key === "a" || event.key === "A") option = "a";
  else if (event.key === "b" || event.key === "B") option = "b";
  else if (event.key === "c" || event.key === "C") option = "c";
  else if (event.key === "1") frameKey = "mock";
  else if (event.key === "2") frameKey = "read";
  else if (event.key === "3") frameKey = "min";
  else if (event.key === "h" || event.key === "H") chromeOn = !chromeOn;
  else return;
  renderChrome();
});

function rectsOverlap(a, b) {
  return a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5;
}

window.audit = function audit() {
  const winBox = win.getBoundingClientRect();
  const problems = [];
  const scrub = scrubber.getBoundingClientRect();
  [num, rest, page.querySelector(".prose")].forEach((node) => {
    const box = node.getBoundingClientRect();
    const visible = node === rest ? box.left < winBox.right - 240 || FRAMES[frameKey].w >= 818 : true;
    if (visible && rectsOverlap(scrub, box)) problems.push(`scrubber covers ${node.className || node.tagName}`);
  });
  win.querySelectorAll(".hit").forEach((node) => {
    const box = node.getBoundingClientRect();
    const center = box.top - winBox.top + box.height / 2;
    if (Math.abs(center - 24) > 0.5) problems.push(`${node.dataset.icon} center ${center.toFixed(2)}`);
    if (box.left < winBox.left - 0.5 || box.right > winBox.right + 0.5) problems.push(`${node.dataset.icon} leaves the window`);
  });
  const titleBox = title.getBoundingClientRect();
  const titleCenter = titleBox.top - winBox.top + titleBox.height / 2;
  if (Math.abs(titleCenter - 27) > 0.5) problems.push(`title center ${titleCenter.toFixed(2)}`);
  const fadeIcons = [...win.querySelectorAll(".extra")];
  fadeIcons.forEach((icon) => {
    const box = icon.getBoundingClientRect();
    if (rectsOverlap(box, titleBox)) problems.push(`${icon.dataset.icon} covers the title`);
  });
  const prose = page.querySelector(".prose");
  if (prose.scrollHeight - prose.clientHeight > 1) problems.push(`prose clips ${prose.scrollHeight - prose.clientHeight}px`);
  const noteBox = note.getBoundingClientRect();
  if (noteBox.bottom > margin.getBoundingClientRect().bottom + 0.5) problems.push("note leaves the margin");
  document.documentElement.dataset.icons = [...win.querySelectorAll(".hit")].map((node) => node.dataset.icon).join(",");
  return problems;
};

renderChrome();
