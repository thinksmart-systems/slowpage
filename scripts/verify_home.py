"""Isolated launch verification for the three product home states."""
import json
import os
from pathlib import Path
import tempfile
import time
from zipfile import ZipFile


def library_journey(api, out, pid, metrics, ipc):
    """Check settled native surfaces with motion, without sending a chat."""
    window = metrics["id"]
    results = []

    def step(label, action, ready):
        clicked = api.click_named(pid, action)
        deadline = time.monotonic() + 8
        names, dump = [], ""
        while clicked and time.monotonic() < deadline:
            time.sleep(0.35)
            names, dump = api.ax_names(pid)
            if ready(names):
                break
        (out / f"{label}-ax.txt").write_text(dump)
        api.capture(window, out / f"{label}.png")
        ok = clicked and ready(names)
        results.append(api.check(label, "shell", "window", "pass" if ok else "fail",
                                 f"pressed={clicked}, reached requested state={ok}", [f"{label}.png"]))
        return names if ok else []

    titles = ["朝花夕拾", "Pride and Prejudice", "gpt3"]

    def library(names):
        return ("全部书籍" in names and "首页" in names
                and not {"书架", "继续阅读", "阅读对话"}.intersection(names)
                and all(names.count(title) == 1 for title in titles))

    def ordered(names, expected, first):
        if not library(names) or [n for n in names if n in titles] != expected:
            return False
        try:
            layout = json.loads((ipc / "layout.json").read_text())
        except (OSError, ValueError):
            return False
        ids = {node["id"] for node in layout["nodes"]}
        return first in ids and not {"cover.0", "list.0"}.issubset(ids)

    def presentation(mode):
        # A native AXButton exposes the book title as one accessible action,
        # not its cover illustration or the decorative imprint on a jacket.
        try:
            return json.loads((ipc / "geometry.json").read_text())["presentation"] == mode
        except (OSError, ValueError, KeyError):
            return False

    if not step("library-quiet", "书库", lambda n: ordered(n, titles, "cover.0")
                and presentation("grid") and "高亮与笔记" not in n and "搜索书库" in n and "侧边栏" not in n):
        return results
    if not step("library-editions", "书衣", lambda n: ordered(n, titles, "cover.0")
                and presentation("editions")):
        return results
    if not step("library-list", "列表", lambda n: ordered(n, titles, "list.0")):
        return results
    if not step("library-order", "排序方式", lambda n: ordered(n, titles, "list.0")
                and {"最近", "书名", "作者"}.issubset(n)):
        return results
    if not step("library-title", "书名", lambda n: ordered(n, titles[::-1], "list.0")):
        return results
    if not step("library-jackets-title", "书衣", lambda n: ordered(n, titles[::-1], "cover.0")
                and presentation("editions") and "作者" not in n):
        return results
    if not step("library-grid", "网格", lambda n: ordered(n, titles[::-1], "cover.0") and presentation("grid")):
        return results
    for index in range(2):
        if not step(f"library-tools-{index}", "更多", lambda n: library(n) and "高亮与笔记" in n):
            return results
        if not step(f"library-talk-{index}", "对话", lambda n: {"Alan", "阅读对话", "问 Alan…", "下一本"}.issubset(n)
                    and "高亮与笔记" not in n):
            return results
        if index and not step("library-chat-jackets", "书衣", lambda n: "Alan" in n
                              and "高亮与笔记" not in n and presentation("editions")):
            return results
        if not step(f"library-collapse-{index}", "对话", library):
            return results
    if not step("library-restore", "网格", lambda n: library(n) and presentation("grid")):
        return results
    if not step("library-filters", "更多", lambda n: "PDF" in n and "高亮与笔记" in n):
        return results
    filtered = step("library-pdf", "PDF", lambda names: names.count("gpt3") == 1
                    and "朝花夕拾" not in names and "Pride and Prejudice" not in names
                    and "高亮与笔记" not in names)
    if not filtered:
        return results
    if step("library-read", "gpt3", lambda names: "返回" in names and "首页" not in names
            and "Language Models are Few-Shot Learners" in names
            and "2/75" in api.page_numbers(names)):
        # The reader intentionally ignores pointer events on invisible controls.
        mouse = api.compile_mouse(out)
        api.reveal_lights(mouse, metrics)
        time.sleep(0.8)
        api.capture(window, out / "library-reader-hover.png")
        step("library-back", "返回", lambda names: "首页" in names and "PDF" in names
             and names.count("gpt3") == 1 and "朝花夕拾" not in names
             and "阅读对话" not in names)
        api.park_mouse(mouse, metrics["screen_h"])
    return results


def turn_and_save(api, pid, support, book, prior):
    if not api.click_named(pid, "下一页"):
        return None
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        time.sleep(0.2)
        try:
            store = json.loads((support / "settings.json").read_text())
        except (OSError, ValueError):
            continue
        row = next((r for r in store.get("history", []) if r["path"] == book), {})
        for excerpt in store.get("passages", []):
            if (excerpt["path"] == book and excerpt["page"] == 2
                    and excerpt["offset"] > 0 and excerpt["text"] not in ("", prior)
                    and all(excerpt[k] == row.get(k) for k in ("path", "page", "href", "offset"))):
                return excerpt
    return None


def relaunch(api, out, env, tool, saved):
    # Reuse the product's persisted store. Only IPC is fresh for this process.
    ipc = Path(env["SUPERREADER_SUPPORT_DIR"]) / "relaunch-ipc"
    ipc.mkdir()
    env = dict(env, SLOWPAGE_IPC_DIR=str(ipc))
    state = api.launch(out, "home-relaunch", env, lambda names: "继续阅读" in names, 45)
    try:
        pid = state["pid"]
        names, dump = api.ax_names(pid)
        (out / "home-relaunch-ax.txt").write_text(dump)
        chrome = ipc / "chrome.json"
        layout = json.loads(chrome.read_text()) if chrome.exists() else {}
        metrics, _, _ = api.lookup_content_window(tool, pid, layout)
        if metrics:
            api.capture(metrics["id"], out / "home-relaunch.png")
        restored = (metrics is not None and saved["text"] in dump and "继续阅读" in names
                    and not {"全部书籍", "阅读对话", "高亮与笔记"}.intersection(names))
        opened = False
        if restored and api.click_named(pid, "继续阅读"):
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline:
                time.sleep(0.4)
                names, dump = api.ax_names(pid)
                (out / "home-reopened-ax.txt").write_text(dump)
                if any(n.startswith("2/") and n.endswith("页") for n in names):
                    opened = "朝花夕拾" in names and "继续阅读" not in names
                    break
            if opened:
                api.capture(metrics["id"], out / "home-reopened.png")
        return api.check("home-relaunch", "shell", "window",
                         "pass" if restored and opened else "fail",
                         f"saved passage visible={restored}, reopened page 2={opened}")
    finally:
        api.finish_launch(state)


def run(api, out):
    tool = api.compile_window_id(out)
    results = []
    with tempfile.TemporaryDirectory(prefix="slowpage-home-") as tmp:
        base = Path(tmp).resolve()
        source = base / "empty-source"
        source.mkdir()
        zhao = api.FIXTURES / "zhaohua.epub"
        with ZipFile(zhao) as archive:
            chapter = next(n for n in archive.namelist() if n.endswith("-0-0.txt.html"))
            page = archive.read(chapter).decode().replace("\n", "")
            at = page.index("我常想在")
            passage = "。".join(page[at:].split("。")[:2]) + "。"
        with ZipFile(api.PRIDE) as archive:
            page = archive.read("epub/text/chapter-1.xhtml").decode()
            at = page.index("It is a truth universally")
            english = page[at:].split("</p>")[0]
        now = int(time.time() * 1000)
        history = [
            dict(path=str(zhao), href=chapter, page=1, mark="小引", openedAt=now-600000),
            dict(path=str(api.PRIDE), href="epub/text/chapter-1.xhtml", page=1,
                 mark="Chapter I", openedAt=now-86400000),
            dict(path=str(api.GPT3), page=2, openedAt=now-172800000),
        ]
        # A supplied printed line identifies the PDF without using any user data.
        lines = [passage, english, "Language Models are Few-Shot Learners"]
        excerpts = [dict(row, offset=0, href=row.get("href", ""), text=line)
                    for row, line in zip(history, lines)]
        # Optional local fixtures stress long titles without changing the saved passage.
        books = list(history)
        for path in filter(None, os.environ.get("SPIKE_GALLERY_EPUBS", "").split(os.pathsep)):
            books.append(dict(path=str(Path(path).resolve(strict=True)), page=1,
                              openedAt=now-len(books)*86400000))
        alternate = [dict(row) for row in history]
        alternate[1]["openedAt"] = now
        for name, saved, ready in [
            ("empty", {}, "打开一本书"),
            ("compact", {"history": history, "passages": excerpts}, "继续阅读"),
            ("english", {"history": alternate, "passages": excerpts}, "继续阅读"),
            ("books", {"history": books}, "打开其他书籍"),
            ("resume", {"history": history, "passages": excerpts}, "继续阅读"),
        ]:
            turned = None
            support = base / name
            support.mkdir()
            (support / "settings.json").write_text(json.dumps(saved))
            env = api.child_env({
                "SUPERREADER_SUPPORT_DIR": str(support),
                "SUPERREADER_LIBRARY": str(source),
                "SLOWPAGE_IPC_DIR": str(support / "ipc"),
                "SPIKE_WINDOW": {"compact": "578x528", "english": "1440x900", "books": "1440x900"}.get(name, "1200x800"),
            })
            (support / "ipc").mkdir()
            state = api.launch(out, "home-" + name, env, lambda names: ready in names, 45)
            try:
                time.sleep(0.6)
                names, dump = api.ax_names(state["pid"])
                (out / f"home-{name}-ax.txt").write_text(dump)
                path = out / f"home-{name}.png"
                chrome_path = support / "ipc" / "chrome.json"
                chrome = json.loads(chrome_path.read_text()) if chrome_path.exists() else {}
                metrics, rows, _ = api.lookup_content_window(tool, state["pid"], chrome)
                window = metrics["id"] if metrics and state["alive"] else None
                if not window:
                    results.append(api.check("home-" + name, "shell", "window", "fail",
                                             f"Missing content window {api.describe_windows(rows)}, see home-{name}.log"))
                    break
                api.capture(window, path)
                ok = ready in names and "书库" in names and not (
                    {"全部书籍", "阅读对话", "高亮与笔记"} & set(names))
                if name in ("resume", "compact"):
                    ok = ok and passage in dump and english not in dump
                if name == "english":
                    ok = ok and english in dump and passage not in dump
                results.append(api.check("home-" + name, "shell", "window",
                                         "pass" if ok else "fail", ready, [path.name]))
                if name == "compact" and ok:
                    # Both options change the excerpt in place, even at minimum width.
                    for key, title, expected in [("english", "Pride and Prejudice", english),
                                                 ("pdf", "gpt3", lines[2]),
                                                 ("back", "朝花夕拾", passage)]:
                        clicked = api.click_named(state["pid"], "切换到" + title)
                        deadline = time.monotonic() + 6
                        while clicked and time.monotonic() < deadline:
                            time.sleep(0.25)
                            names, dump = api.ax_names(state["pid"])
                            if expected in names and "继续阅读" in names:
                                break
                        changed = clicked and expected in names and "继续阅读" in names
                        step = "home-switch-" + key
                        (out / f"{step}-ax.txt").write_text(dump)
                        api.capture(window, out / f"{step}.png")
                        results.append(api.check(step, "shell", "window",
                                                 "pass" if changed else "fail",
                                                 title, [f"{step}.png"]))
                        if not changed:
                            break
                if name == "books" and ok:
                    results.extend(library_journey(api, out, state["pid"], metrics, support / "ipc"))
                if name == "resume" and ok:
                    clicked = api.click_named(state["pid"], "继续阅读")
                    deadline = time.monotonic() + 12
                    while clicked and time.monotonic() < deadline:
                        try:
                            chrome = json.loads(chrome_path.read_text())
                        except (OSError, ValueError):
                            chrome = {}
                        if chrome.get("reading"):
                            break
                        time.sleep(0.1)
                    time.sleep(1.0)
                    if chrome_path.exists():
                        chrome = json.loads(chrome_path.read_text())
                    _, reading_dump = api.ax_names(state["pid"])
                    (out / "home-open-ax.txt").write_text(reading_dump)
                    metrics, rows, _ = api.lookup_content_window(tool, state["pid"], chrome)
                    if metrics:
                        api.capture(metrics["id"], out / "home-open.png")
                    opened = (clicked and metrics and chrome.get("reading") is True
                              and chrome.get("immersive") is True and "继续阅读" not in reading_dump)
                    results.append(api.check("home-open", "shell", "window",
                                             "pass" if opened else "fail",
                                             f"pressed={clicked} reading={chrome.get('reading')} "
                                             f"immersive={chrome.get('immersive')}"))
                    if opened:
                        turned = turn_and_save(api, state["pid"], support, str(zhao), passage)
                        results.append(api.check("home-turn", "shell", "window",
                                                 "pass" if turned else "fail",
                                                 "Second page and matching new excerpt persisted"))
                        _, dump = api.ax_names(state["pid"])
                        (out / "home-turn-ax.txt").write_text(dump)
            finally:
                api.finish_launch(state)
            if turned:
                results.append(relaunch(api, out, env, tool, turned))
    return results
