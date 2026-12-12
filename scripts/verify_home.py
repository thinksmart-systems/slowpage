"""Isolated launch verification for the three product home states."""
import json
from pathlib import Path
import tempfile
import time
from zipfile import ZipFile


def library_journey(api, out, pid, metrics):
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

    def has_book(names, title):
        return any(n == title or n.startswith("继续阅读 " + title + " ") for n in names)

    def library(names):
        return ("书架" in names and "你的阅读助手" not in names
                and has_book(names, "朝花夕拾") and has_book(names, "gpt3"))

    if not step("library-quiet", "书库", library):
        return results
    if not step("library-talk", "对话", lambda names: "你的阅读助手" in names):
        return results
    if not step("library-collapse", "对话", library):
        return results
    filtered = step("library-pdf", "PDF", lambda names: has_book(names, "gpt3")
                    and not has_book(names, "朝花夕拾") and not has_book(names, "Pride and Prejudice"))
    if not filtered:
        return results
    action = next(n for n in filtered if has_book([n], "gpt3"))
    if step("library-read", action, lambda names: "返回" in names and "书架" not in names
            and "Language Models are Few-Shot Learners" in names
            and "2/75" in api.page_numbers(names)):
        # The reader intentionally ignores pointer events on invisible controls.
        mouse = api.compile_mouse(out)
        api.reveal_lights(mouse, metrics)
        time.sleep(0.8)
        api.capture(window, out / "library-reader-hover.png")
        step("library-back", "返回", lambda names: "书架" in names and has_book(names, "gpt3")
             and "你的阅读助手" not in names)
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
                    and not {"全部书籍", "你的阅读助手", "高亮与笔记"}.intersection(names))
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
        for name, saved, ready in [
            ("empty", {}, "打开一本书"),
            ("books", {"history": history}, "打开其他书籍"),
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
                "SPIKE_WINDOW": "1200x800",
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
                    {"全部书籍", "你的阅读助手", "高亮与笔记"} & set(names))
                if name == "resume":
                    ok = ok and passage in dump and english not in dump
                results.append(api.check("home-" + name, "shell", "window",
                                         "pass" if ok else "fail", ready, [path.name]))
                if name == "books" and ok:
                    results.extend(library_journey(api, out, state["pid"], metrics))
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
