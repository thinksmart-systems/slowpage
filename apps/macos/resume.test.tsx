// Run through scripts/test-resume.py so all private state is synthetic.
import { expect, open, test } from "nsh/test";

test("the selected passage leads to next-book controls without sending data", async () => {
  const app = await open(".", { platform: "macos", width: 800, height: 580 });
  const text = () => app.texts().join("\n");
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.waitFor("id:resume-book.book-1", {timeout: 20000});
  expect(text()).not.toContain("全部书籍");
  expect(text()).not.toContain("阅读对话");
  expect(text()).not.toContain("Private sample");
  expect(text()).not.toContain("The third saved line.");
  await app.press("id:resume-book.book-1");
  await app.waitFor("text:第二本书的原文。");
  expect(text()).not.toContain("The first saved line.");
  await app.press("下一本");
  expect(text()).toContain("Field Guide");
  await app.press("id:next-time.半小时");
  await app.press("id:next-energy.可以专注");
  await app.press("id:next-notes");
  await app.press("id:next-memory");
  expect(text()).toContain("不用笔记");
  expect(text()).toContain("不用个人记忆");
  await app.press("确认已读完");
  await app.press("撤销读完");
  expect(text()).toContain("请 Alan 选书");
  expect(text()).not.toContain("正在选书");
  await app.press("返回");
  await app.waitFor("text:第二本书的原文。");
  await app.press("id:resume-book.book-2");
  await app.waitFor("text:The third saved line.");
}, 30000);

test("notes are private until requested, searchable, and reopen their own book", async () => {
  const app = await open(".", { platform: "macos", width: 1280, height: 800 });
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.waitFor("text:/ 03", {timeout: 20000});
  await app.press("书库");
  if (app.texts().includes("下一本")) await app.press("书库");
  expect(app.texts().join("|")).not.toContain("高亮与笔记");
  await app.press("更多");
  await app.press("高亮与笔记");
  await app.waitFor("text:Private sample");
  expect(app.texts().join("\n")).not.toContain("Never show");
  await app.press("搜索书库");
  await app.type("text:搜索书名、作者", "Private");
  await app.waitFor("text:Original example");
  await app.press("回到原文，Field Guide   ·   第 1 页");
  expect(app.texts().join("\n")).not.toContain("全部书籍");
  expect(app.texts().join("\n")).toContain("Field Guide");
}, 30000);

test("library sort survives filters and leaves the Home passage alone", async () => {
  const app = await open(".", { platform: "macos", width: 578, height: 528 });
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.waitFor("text:/ 03", {timeout: 20000});
  await app.press("书库");
  if (app.texts().includes("下一本")) await app.press("书库");
  await app.waitFor("text:04");
  const titles = () => app.texts().filter((t, i, all) =>
    ["Field Guide", "Folder Book", "Plain Essay"].includes(t) && all[i + 2] !== t
  ).join("|");
  await app.press("id:shelf-sort");
  expect(app.texts()).toContain("作者");
  await app.press("id:shelf-order.title");
  expect(app.texts()).not.toContain("作者");
  expect(titles()).toBe("Field Guide|Folder Book|Plain Essay");
  await app.press("id:shelf-view.editions");
  expect(app.texts().join("|")).toContain("slowpage editions");
  await app.press("id:shelf-view.list");
  expect(app.texts().join("|")).not.toContain("slowpage editions");
  await app.press("id:shelf-sort");
  await app.press("id:shelf-order.author");
  expect(titles()).toBe("Folder Book|Field Guide|Plain Essay");
  await app.press("搜索书库");
  await app.type("text:搜索书名、作者", "Field");
  expect(titles()).toBe("Field Guide");
  await app.press("清除搜索");
  expect(titles()).toBe("Folder Book|Field Guide|Plain Essay");
  await app.press("更多");
  await app.press("id:library-section.pdf");
  expect(titles()).toBe("Field Guide");
  await app.press("首页");
  await app.waitFor("text:The first saved line.");
  await app.press("书库");
  expect(titles()).toBe("Folder Book|Field Guide|Plain Essay");
  await app.press("id:shelf-view.grid");
  expect(titles()).toBe("Folder Book|Field Guide|Plain Essay");
}, 30000);

test("search from Home opens one searchable collection and preserves the chosen book", async () => {
  const app = await open(".", { platform: "macos", width: 1200, height: 800 });
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.waitFor("id:resume-book.book-1", {timeout: 20000});
  await app.press("id:resume-book.book-1");
  await app.waitFor("text:第二本书的原文。");
  await app.press("搜索书库");
  await app.waitFor("text:04");
  await app.type("text:搜索书名、作者", "Plain");
  await app.waitFor("text:01");
  await app.press("首页");
  await app.waitFor("text:第二本书的原文。");
  await app.press("书库");
  await app.waitFor("text:04");
}, 30000);

test("opening chat from tools preserves the collection and Alan waits for explicit action", async () => {
  const app = await open(".", { platform: "macos", width: 1200, height: 800 });
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.press("书库");
  await app.press("id:shelf-view.editions");
  await app.press("更多");
  await app.press("对话");
  const content = () => app.texts().join("|");
  expect(content()).toContain("阅读对话");
  expect(content()).toContain("slowpage editions");
  expect(content()).not.toContain("高亮与笔记");
  expect(content()).not.toContain("Private sample");
  expect(content()).not.toContain("Alan 正在思考");
  await app.press("下一本");
  await app.waitFor("text:请 Alan 选书");
  expect(content()).not.toContain("正在选书");
  await app.press("返回");
  expect(content()).toContain("slowpage editions");
  await app.press("对话");
  expect(content()).not.toContain("阅读对话");
}, 30000);

test("the narrow shelf keeps all three views clear of expanded sorting", async () => {
  const app = await open(".", { platform: "macos", width: 898, height: 640 });
  await app.waitFor("text:The first saved line.", {timeout: 20000});
  await app.press("书库");
  await app.press("更多");
  await app.press("对话");
  await app.waitFor("text:阅读对话");
  const mode = "id:shelf-view.editions";
  expect(app.texts()).not.toContain("高亮与笔记");
  expect(app.layout(mode)!.clipped).toBe(false);
  await app.setViewport(678, 640);
  const before = app.layout(mode)!;
  await app.press("id:shelf-sort");
  const sort = app.layout("id:shelf-sort")!;
  const after = app.layout(mode)!;
  expect(sort.y).toBeGreaterThan(after.y + after.height);
  expect(after.x).toBe(before.x);
  expect(after.clipped).toBe(false);
  await app.press("id:shelf-order.author");
  await app.press(mode);
  expect(app.texts()).toContain("slowpage editions");
  expect(app.texts()).not.toContain("高亮与笔记");
  expect(app.texts()).toContain("阅读对话");
}, 30000);
