import { expect, open, test } from "nsh/test";

const openDesktop = () => open(".", { platform: "macos", width: 1280, height: 800 });

// On a cold restore Home rebuilds its toolbar as the first books arrive.
// Wait for that handoff before pressing the destination switcher.
async function showSources(app: Awaited<ReturnType<typeof openDesktop>>) {
  if (app.texts().includes("正在整理书籍…")) {
    await app.waitFor("text:下一本");
  }
  await app.press("书库");
  if (!app.texts().includes("设置")) await app.press("侧边栏");
  await app.waitFor("text:设置");
}

test("first launch is a quiet page and the library is opt-in", async () => {
  const app = await openDesktop();
  const text = () => app.texts().join("\n");
  expect(text()).toContain("打开一本书");
  expect(text()).toContain("从 Apple Books 导入");
  expect(text()).not.toContain("全部书籍");
  expect(text()).not.toContain("阅读对话");
  await app.press("书库");
  expect(text()).toContain("全部书籍");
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

test("library shows sidebar groups with chat closed", async () => {
  const app = await openDesktop();
  await app.press("书库");
  const blob = `\n${app.texts().join("\n")}\n`;
  const at = (label: string) => blob.indexOf(`\n${label}\n`);
  const library = at("书库");
  const notes = at("笔记");
  const lists = at("书单");
  const sources = at("来源");
  const settings = at("设置");
  expect(library).toBeGreaterThanOrEqual(0);
  expect(notes).toBeGreaterThan(library);
  expect(lists).toBeGreaterThan(notes);
  expect(sources).toBeGreaterThan(lists);
  expect(settings).toBeGreaterThan(sources);
  expect(blob).not.toContain("Drop a book to open it");
  expect(blob).not.toContain("Import from Apple Books");
  expect(blob).not.toContain("阅读对话");
  await app.press("对话");
  expect(app.texts().join("\n")).toContain("阅读对话");
  await app.press("对话");
  expect(app.texts().join("\n")).not.toContain("阅读对话");
});

test("an imported source appears under 来源", async () => {
  const app = await openDesktop();
  await app.press("书库");
  const between = (blob: string) => {
    const start = blob.indexOf("\n来源\n");
    const end = blob.indexOf("\n添加来源\n");
    return blob.slice(start, end);
  };
  const before = `\n${app.texts().join("\n")}\n`;
  expect(between(before)).not.toContain("Apple Books");
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  const after = `\n${app.texts().join("\n")}\n`;
  expect(between(after)).toContain("Apple Books");
  expect(after).not.toContain("继续阅读");
  expect(after).not.toContain("书架");
  expect(after).toContain("Plain Essay");
  expect(after).toContain("Field Guide");
  expect(after).toContain("Folder Book");
});

test("添加来源 adds a second source and PDF filters the grid", async () => {
  const app = await openDesktop();
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.press("id:library-section.pdf");
  const pdf = `\n${app.texts().join("\n")}\n`;
  expect(pdf).toContain("Field Guide");
  expect(pdf).not.toContain("Plain Essay");
  await app.press("添加来源");
  await app.press("calibre");
  await app.press("全部书籍");
  await app.waitFor("text:Harbor Notes");
  const both = `\n${app.texts().join("\n")}\n`;
  const start = both.indexOf("\n来源\n");
  const end = both.indexOf("\n添加来源\n");
  const sources = both.slice(start, end);
  expect(sources).toContain("Apple Books");
  expect(sources).toContain("calibre");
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

test("sidebar toggle hides and shows the sidebar", async () => {
  const app = await openDesktop();
  await showSources(app);
  expect(app.texts().join("\n")).toContain("设置");
  await app.press("侧边栏");
  expect(app.texts().join("\n")).not.toContain("设置");
  await app.press("侧边栏");
  expect(app.texts().join("\n")).toContain("设置");
});

test("clear an empty search with the sidebar folded at minimum width", async () => {
  const app = await open(".", { platform: "macos", width: 578, height: 528 });
  await showSources(app);
  await app.press("Apple Books");
  await app.waitFor("text:Field Guide");
  await app.press("id:library-section.pdf");
  await app.type("text:搜索书名、作者", "nomatch");
  const results = app.texts().join("\n");
  expect(results).toContain("搜索「nomatch」");
  expect(results).toContain("没有匹配的书籍");
  expect(results).not.toContain("Field Guide");
  await app.press("侧边栏");
  await app.press("清除搜索");
  const restored = app.texts().join("\n");
  expect(restored).toContain("Field Guide");
  expect(restored).not.toContain("Plain Essay");
  expect(restored).not.toContain("清除搜索");
  // The destination switcher still says 书库 after the sidebar is folded.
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
  await app.press("高亮与笔记");
  expect(app.texts().join("\n")).toContain("在书中查看批注");
  await app.press("设置");
  const settings = app.texts().join("\n");
  expect(settings).toContain("阅读设置");
  expect(settings).not.toContain("0 本");
});
