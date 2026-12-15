import { expect, open, test } from "nsh/test";

test("the shell does not offer the bare shelf picker", async () => {
  const app = await open(".");
  const blob = app.texts().join("\n");
  expect(blob).toContain("书库");
  expect(blob).not.toContain("Choose Folder");
  expect(blob).not.toContain("Import from Apple Books");
});

test("denied import offers a folder on Home without losing file open", async () => {
  const app = await open(".", { platform: "macos", width: 578, height: 528 });
  await app.press("从 Apple Books 导入");
  await app.waitFor("text:选择书籍文件夹");
  const home = app.texts().join("\n");
  expect(home).toContain("没有权限读取书库");
  expect(home).toContain("文件和文件夹");
  expect(home).toContain("打开一本书");
  expect(home).toContain("从 Apple Books 导入");
  expect(home).not.toContain("将 EPUB 或 PDF 拖到这里");
  await app.press("从 Apple Books 导入");
  await app.waitFor("text:选择书籍文件夹");
  await app.press("书库");
  const library = app.texts().join("\n");
  expect(library).toContain("没有权限读取书库");
  expect(library).not.toContain("Library access is off");
  expect(library).toContain("Apple Books");
  expect(library).toContain("calibre");
  expect(library).toContain("添加文件夹");
  await app.press("首页");
  expect(app.texts().join("\n")).toContain("选择书籍文件夹");
});
