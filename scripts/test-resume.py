"""Run the resume journey on isolated reading history, never on a user profile."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
APPLE = ROOT / "spikes/library/fixtures/apple"


def seed(directory):
    books = ["Plain Essay.epub", "Field Guide.pdf", "Folder Book"]
    lines = ["The first saved line.", "第二本书的原文。", "The third saved line."]
    history = [
        dict(path=str(APPLE / name), page=i + 1, total=34, offset=0,
             href="" if i == 1 else "a.xhtml", openedAt=1777777777000 - i)
        for i, name in enumerate(books)
    ]
    passages = [dict(row, text=text) for row, text in zip(history, lines)]
    data = dict(librarySources=["Apple Books"], history=history, passages=passages)
    (directory / "settings.json").write_text(json.dumps(data))
    db = sqlite3.connect(directory / "annotations.sqlite")
    with db:
        db.execute("""CREATE TABLE notes (
            id INTEGER PRIMARY KEY, book TEXT NOT NULL, page INTEGER NOT NULL,
            spine TEXT NOT NULL, start_at INTEGER NOT NULL, end_at INTEGER NOT NULL,
            passage TEXT NOT NULL, body TEXT NOT NULL, author TEXT NOT NULL,
            quads TEXT NOT NULL, text_right REAL NOT NULL)""")
        db.executemany("INSERT INTO notes VALUES(NULL,?,1,'',1,5,?,?,'reader','[]',25)", [
            (history[1]["path"], "Original example", "Private sample"),
            ("/unavailable/other.pdf", "Unrelated", "Never show"),
        ])
    db.close()


with tempfile.TemporaryDirectory(prefix="slowpage-resume-") as tmp:
    support = Path(tmp).resolve()
    seed(support)
    env = dict(os.environ, SUPERREADER_SUPPORT_DIR=str(support), SPIKE_LANG="en",
               SUPERREADER_LIBRARY=str(APPLE), SPIKE_REDUCE_MOTION="1",
               SLOWPAGE_IPC_DIR=str(support / "ipc"))
    env.pop("SUPERREADER_FORM_FIXTURE", None)
    (support / "ipc").mkdir()
    subprocess.run(["nsh", "test", "resume.test.tsx", "-j", "1"],
                   env=env, cwd=ROOT / "apps/macos", check=True)
