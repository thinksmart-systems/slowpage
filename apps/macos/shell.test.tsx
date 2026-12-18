import { expect, open, test } from "nsh/test";

const openDesktop = () => open(".", { platform: "macos", width: 1280, height: 800 });

// On a cold restore Home rebuilds its toolbar as the first books arrive.
// Wait for that handoff before pressing the destination switcher.
async function enterLibrary(app: Awaited<ReturnType<typeof openDesktop>>) {
  if (app.texts().some((line) => line.startsWith("正在导入 "))) {
    await app.waitFor("text:下一本");
  }
  await app.press("书库");
  if (app.texts().includes("下一本") || app.texts().includes("打开其他书籍")) {
    await app.press("书库");
  }
}

async function showSources(app: Awaited<ReturnType<typeof openDesktop>>) {
  await enterLibrary(app);
  if (!app.texts().includes("Apple Books")) await app.press("更多");
  await app.waitFor("text:Apple Books");
}

test("first launch is a quiet page and the library is opt-in", async () => {
  const app = await openDesktop();
  const text = () => app.texts().join("\n");
  expect(text()).toContain("打开一本书");
  expect(text()).not.toContain("将 EPUB 或 PDF 拖到这里");
  expect(text()).toContain("从 Apple Books 导入");
  expect(text()).not.toContain("全部书籍");
  expect(text()).not.toContain("阅读对话");
  await app.press("书库");
  expect(text()).toContain("Apple Books");
  await app.press("首页");
  expect(text()).toContain("打开一本书");
  expect(text()).not.toContain("全部书籍");
});

test("no spike title", async () => {
  const app = await openDesktop();
  await app.press("书库");
  expect(app.texts().join("\n")).not.toContain("SuperReader spike");
});

test("no night mode", async () => {
  const app = await openDesktop();
  await app.press("书库");
  expect(app.texts().join("\n").toLowerCase()).not.toContain("night");
});

test("no theme switch", async () => {
  const app = await openDesktop();
  await app.press("书库");
  expect(app.texts().join("\n").toLowerCase()).not.toContain("theme");
});

test("no spread", async () => {
  const app = await openDesktop();
  await app.press("书库");
  expect(app.texts().join("\n").toLowerCase()).not.toContain("spread");
});

test("library has no sidebar and opens tools on request", async () => {
  const app = await openDesktop();
  await app.press("书库");
  const blob = app.texts().join("\n");
  expect(blob).not.toContain("侧边栏");
  expect(blob).not.toContain("设置");
  expect(blob).not.toContain("高亮与笔记");
  await app.press("更多");
  expect(app.texts()).toContain("设置");
  expect(app.texts()).toContain("高亮与笔记");
  expect(blob).not.toContain("Drop a book to open it");
  expect(blob).not.toContain("Import from Apple Books");
  expect(blob).not.toContain("阅读对话");
  await app.press("对话");
  expect(app.texts().join("\n")).toContain("阅读对话");
  await app.press("对话");
  expect(app.texts().join("\n")).not.toContain("阅读对话");
});

test("imported sources and counts appear in library tools", async () => {
  const app = await openDesktop();
  await app.press("书库");
  await app.press("Apple Books");
  await app.waitFor("text:Cloud Copy");
  const after = `\n${app.texts().join("\n")}\n`;
  await app.press("更多");
  expect(app.texts().join("\n")).toContain("Apple Books\n4");
  await app.keyboard.press("escape");
  expect(after).not.toContain("继续阅读");
  expect(after).not.toContain("书架");
  expect(after).toContain("Plain Essay");
  expect(after).toContain("Field Guide");
  expect(after).toContain("Folder Book");
  expect(after).toContain("iCloud · 点按下载");

  // Source setup and the first visit to a populated library are distinct.
  await app.press("首页");
  await app.press("书库");
  await app.waitFor("text:Field Guide");
  const collection = app.texts().join("\n");
  expect(collection).not.toContain("添加来源");
  await app.press("书衣");
  expect(app.texts().join("\n")).toContain("Field Guide");
});

test("添加来源 adds a second source and PDF filters the grid", async () => {
  const app = await openDesktop();
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.press("更多");
  await app.press("id:library-section.pdf");
  const pdf = `\n${app.texts().join("\n")}\n`;
  expect(pdf).toContain("Field Guide");
  expect(pdf).not.toContain("Plain Essay");
  expect(pdf).not.toContain("高亮与笔记");
  await app.press("更多");
  expect(app.texts()).not.toContain("从 calibre 导入");
  await app.press("添加来源");
  expect(app.texts()).toContain("从 Apple Books 导入");
  await app.press("添加来源");
  expect(app.texts()).not.toContain("从 calibre 导入");
  await app.press("添加来源");
  await app.press("从 calibre 导入");
  // Let the import overlay finish updating the toolbar before pressing More.
  await app.waitUntil(() => !app.texts().some((line) => line.startsWith("正在导入 ")));
  await app.press("更多");
  await app.press("id:library-section.all-books");
  await app.waitFor("text:Harbor Notes");
  const both = `\n${app.texts().join("\n")}\n`;
  await app.press("更多");
  const sources = app.texts().join("\n");
  expect(sources).toContain("Apple Books\n4");
  expect(sources).toContain("calibre\n");
  expect(both).toContain("Harbor Notes");
  expect(both).toContain("Plain Essay");
});

// A missing cover has the book title and author painted on its plate too.
// Read the caption following that plate, preserving any duplicate shelf rows.
function captions(texts: string[]) {
  return texts.filter((title, i) => title !== "Field Guide" || texts[i + 2] !== title);
}

test("one shelf shows each opened book once with the latest first", async () => {
  const app = await open(".", { platform: "macos", width: 1280, height: 800, clock: {} });
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.waitFor("text:Plain Essay");
  await app.press("Plain Essay");
  let blob = `\n${app.texts().join("\n")}\n`;
  expect(blob).toContain("Plain Essay");
  expect(blob).not.toContain("\n书库\n");
  await app.keyboard.press("escape");
  expect(app.texts().join("\n")).not.toContain("书库");
  await app.keyboard.press("escape");
  blob = `\n${app.texts().join("\n")}\n`;
  expect(blob).toContain("\n书库\n");
  expect(blob).toContain("第 1 页");
  await app.press("Field Guide");
  blob = `\n${app.texts().join("\n")}\n`;
  expect(blob).toContain("Field Guide");
  expect(blob).not.toContain("\n书库\n");
  await app.keyboard.press("mod+[");
  blob = `\n${app.texts().join("\n")}\n`;
  expect(blob).toContain("\n书库\n");
  expect(blob).not.toContain("\n继续阅读\n");
  const titles = captions(app.texts()).filter(t => t === "Plain Essay" || t === "Field Guide");
  expect(titles.join("|")).toBe("Field Guide|Plain Essay");
  expect(blob).toContain("第 1 页");
});

test("Escape dismisses library tools without leaving the collection", async () => {
  const app = await openDesktop();
  await enterLibrary(app);
  if (!app.texts().includes("设置")) {
    await app.press("更多");
  }
  expect(app.texts()).toContain("设置");
  await app.keyboard.press("escape");
  expect(app.texts()).not.toContain("设置");
  expect(app.texts()).not.toContain("下一本");
  expect(
    app.texts().includes("Apple Books") || app.texts().includes("Field Guide"),
  ).toBe(true);
});

test("clear an empty search at minimum width", async () => {
  const app = await open(".", { platform: "macos", width: 578, height: 528 });
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.press("更多");
  await app.press("id:library-section.pdf");
  await app.press("搜索书库");
  await app.type("text:搜索书名、作者", "nomatch");
  const results = app.texts().join("\n");
  expect(results).toContain("搜索「nomatch」");
  expect(results).toContain("没有匹配的书籍");
  expect(results).not.toContain("Field Guide");
  await app.press("清除搜索");
  const restored = app.texts().join("\n");
  expect(restored).toContain("Field Guide");
  expect(restored).not.toContain("Plain Essay");
  expect(restored).not.toContain("清除搜索");
  expect(restored).toContain("续读");
  expect(restored).toContain("书库");
  expect(restored).not.toContain("高亮与笔记");
  expect(restored).not.toContain("添加来源");
  expect(restored).not.toContain("设置");
});

test("notes and reading settings explain where the actions live", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.press("更多");
  await app.press("高亮与笔记");
  expect(app.texts().join("\n")).toContain("在书中查看笔记");
  await app.press("更多");
  await app.press("设置");
  const settings = app.texts().join("\n");
  expect(settings).toContain("阅读设置");
  expect(settings).not.toContain("0 本");
});

const ALIGN_TOLERANCE_PT = 0.5;

function assertToolbarAlignedAndUnclipped(
  app: Awaited<ReturnType<typeof openDesktop>>,
  selectors: string[],
  viewportW: number,
  viewportH: number,
) {
  const boxes = selectors.map((selector) => {
    const box = app.layout(selector);
    expect(box).not.toBeNull();
    const rect = box!;
    expect(rect.hidden).toBe(false);
    expect(rect.clipped).toBe(false);
    expect(rect.width).toBeGreaterThan(0);
    expect(rect.height).toBeGreaterThan(0);
    expect(rect.x).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
    expect(rect.y).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
    expect(rect.x + rect.width).toBeLessThanOrEqual(viewportW + ALIGN_TOLERANCE_PT);
    expect(rect.y + rect.height).toBeLessThanOrEqual(viewportH + ALIGN_TOLERANCE_PT);
    return { selector, rect };
  });

  const baselineCenterY = boxes[0].rect.y + boxes[0].rect.height / 2;
  for (const { rect } of boxes.slice(1)) {
    const centerY = rect.y + rect.height / 2;
    expect(Math.abs(centerY - baselineCenterY)).toBeLessThanOrEqual(ALIGN_TOLERANCE_PT);
  }

  const ordered = [...boxes].sort((a, b) => a.rect.x - b.rect.x);
  for (let i = 1; i < ordered.length; i++) {
    const prevRight = ordered[i - 1].rect.x + ordered[i - 1].rect.width;
    expect(ordered[i].rect.x).toBeGreaterThanOrEqual(prevRight - ALIGN_TOLERANCE_PT);
  }
}

test("toolbar and library layout stay aligned within 0.5pt without clipping at 578x528 and 1440x900", async () => {
  for (const [width, height] of [
    [578, 528],
    [1440, 900],
  ] as const) {
    const app = await open(".", { platform: "macos", width, height });
    assertToolbarAlignedAndUnclipped(app, ["续读", "书库"], width, height);

    await enterLibrary(app);
    if (!app.texts().includes("Field Guide")) {
      await showSources(app);
      await app.press("Apple Books");
      await app.waitFor("text:Field Guide");
    }
    if (app.texts().includes("设置")) {
      await app.keyboard.press("escape");
    }
    assertToolbarAlignedAndUnclipped(app, ["首页", "书库", "搜索书库", "更多"], width, height);

    for (const label of ["text:Plain Essay", "text:Folder Book"]) {
      const box = app.layout(label);
      expect(box).not.toBeNull();
      expect(box!.hidden).toBe(false);
      expect(box!.clipped).toBe(false);
      expect(box!.x).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
      expect(box!.y).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
      expect(box!.x + box!.width).toBeLessThanOrEqual(width + ALIGN_TOLERANCE_PT);
      expect(box!.y + box!.height).toBeLessThanOrEqual(height + ALIGN_TOLERANCE_PT);
    }
  }
});

function assertInsideViewport(
  app: Awaited<ReturnType<typeof openDesktop>>,
  selector: string,
  viewportW: number,
  viewportH: number,
) {
  const box = app.layout(selector);
  expect(box).not.toBeNull();
  const rect = box!;
  expect(rect.hidden).toBe(false);
  expect(rect.clipped).toBe(false);
  expect(rect.width).toBeGreaterThan(0);
  expect(rect.height).toBeGreaterThan(0);
  expect(rect.x).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
  expect(rect.y).toBeGreaterThanOrEqual(-ALIGN_TOLERANCE_PT);
  expect(rect.x + rect.width).toBeLessThanOrEqual(viewportW + ALIGN_TOLERANCE_PT);
  expect(rect.y + rect.height).toBeLessThanOrEqual(viewportH + ALIGN_TOLERANCE_PT);
}

test("library search input and filtered results stay unclipped inside viewport bounds", async () => {
  const [width, height] = [1024, 768] as const;
  const app = await open(".", { platform: "macos", width, height });
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Plain Essay");
  if (app.texts().includes("设置")) {
    await app.keyboard.press("escape");
  }

  await app.press("搜索书库");
  assertInsideViewport(app, "text:搜索书名、作者", width, height);

  await app.type("text:搜索书名、作者", "Plain");
  await app.waitFor("text:Plain Essay");
  const filtered = app.texts().join("\n");
  expect(filtered).toContain("Plain Essay");
  expect(filtered).not.toContain("Field Guide");
  assertInsideViewport(app, "text:Plain Essay", width, height);

  await app.press("清除搜索");
  await app.waitFor("text:Folder Book");
  assertInsideViewport(app, "text:Folder Book", width, height);
  assertInsideViewport(app, "text:Plain Essay", width, height);
});

test("tools menu, settings, and toolbar stay within bounds across 1024x768 and 1440x900 viewports", async () => {
  for (const [width, height] of [
    [1024, 768],
    [1440, 900],
  ] as const) {
    const app = await open(".", { platform: "macos", width, height });
    await enterLibrary(app);
    assertToolbarAlignedAndUnclipped(app, ["首页", "书库", "搜索书库", "更多"], width, height);

    await app.press("更多");
    assertInsideViewport(app, "text:设置", width, height);
    assertInsideViewport(app, "text:高亮与笔记", width, height);
    await app.press("设置");
    await app.waitFor("text:阅读设置");
    assertInsideViewport(app, "text:阅读设置", width, height);
    await app.press("更多");
    await app.press("高亮与笔记");
    await app.waitFor("text:在书中查看笔记");
    assertInsideViewport(app, "text:在书中查看笔记", width, height);
  }
});
