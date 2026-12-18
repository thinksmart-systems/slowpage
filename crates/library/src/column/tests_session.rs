use super::*;
use crate::margin::{begin_card, CardKey, Face, LivePage, MarginInk, NoteField};

pub(super) fn live(book: &str, page: u32) -> LivePage {
    LivePage {
        book: book.to_string(),
        spine: "c1.xhtml".to_string(),
        page,
        page_w: 100.0,
        page_h: 100.0,
        moving: false,
    }
}

pub(super) fn here(page: u32) -> Place {
    Place {
        href: "c1.xhtml".to_string(),
        page,
        offset: 0,
    }
}

pub(super) fn pdf_page(page: u32) -> Place {
    Place {
        href: String::new(),
        page,
        offset: 0,
    }
}

pub(super) fn publish(
    book: &str,
    query: &str,
    generation: u64,
    hits: Vec<Hit>,
    seen: u32,
    total: u32,
    done: bool,
) -> Scan {
    Scan {
        book: book.to_string(),
        query: query.to_string(),
        generation,
        hits,
        seen,
        total,
        text_units: seen,
        empty_units: 0,
        failed_units: 0,
        done,
        nav: 0,
    }
}

#[test]
fn a_bookmark_survives_reopen_undo_and_stays_on_its_book() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path();
    let marks = Marks::open(path).unwrap();
    let mut column = Column {
        book: "a.epub".to_string(),
        ..Column::default()
    };
    column = toggle_mark(
        &column,
        &marks,
        &Place {
            href: "c1.xhtml".to_string(),
            page: 2,
            offset: 4,
        },
        "信",
        0,
    )
    .unwrap();
    assert_eq!(column.marks.len(), 1);
    assert_eq!(column.marks[0].label, "信");
    drop(marks);
    let marks = Marks::open(path).unwrap();
    let loaded = marks.list("a.epub").unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(marks.list("b.epub").unwrap().is_empty());
    let id = loaded[0].id;
    column.marks = loaded;
    column = delete_mark(&column, &marks, id, 1_000).unwrap();
    assert!(column.marks.is_empty());
    assert!(column.undo.is_some());
    column = undo_delete(&column, &marks).unwrap();
    assert_eq!(column.marks.len(), 1);
    let again = Marks::open(path).unwrap();
    assert_eq!(again.list("a.epub").unwrap().len(), 1);
    assert!(again.list("b.epub").unwrap().is_empty());
    let held = Column {
        undo: column.marks.first().cloned(),
        undo_until: 5_000,
        ..column.clone()
    };
    assert!(expire_undo(&held, 4_999).undo.is_some());
    assert!(expire_undo(&held, 5_000).undo.is_none());
    let other = clear_book(&column, "b.epub");
    assert!(other.marks.is_empty());
    assert_eq!(other.book, "b.epub");
    assert_eq!(clear_book(&other, "b.epub").book, "b.epub");
}

#[test]
fn a_query_crosses_units_and_a_late_or_ime_result_does_not_land() {
    let text = "天亮以后。才想起今天要把信送到镇上。";
    let first = hits_in(text, "信", 1, "c1.xhtml", IndexKind::Utf16);
    assert_eq!(first.len(), 1);
    let prefix = text.split('信').next().unwrap();
    assert_eq!(first[0].start, prefix.encode_utf16().count() as u32);
    let more = hits_in("河边还有信。", "信", 2, "c2.xhtml", IndexKind::Utf16);
    let column = type_find(
        &Column {
            book: "a.epub".to_string(),
            mode: Mode::Find,
            ..Column::default()
        },
        "信",
    );
    assert!(column.find.hits.is_empty());
    assert_eq!(column.find.phase, Phase::Searching);
    let report = Scan {
        book: "a.epub".to_string(),
        query: "信".to_string(),
        generation: column.find.generation,
        hits: first.clone(),
        seen: 1,
        total: 2,
        text_units: 1,
        empty_units: 0,
        failed_units: 0,
        done: false,
        nav: 0,
    };
    let (column, jump) = on_scan_publish(&column, &report, &here(1));
    assert!(jump.is_none());
    assert_eq!(column.find.hits.len(), 1);
    let stale = Scan {
        generation: column.find.generation - 1,
        hits: more.clone(),
        ..report.clone()
    };
    let (held, _) = on_scan_publish(&column, &stale, &here(1));
    assert_eq!(held.find.hits.len(), 1);
    let other_book = Scan {
        book: "b.epub".to_string(),
        hits: more.clone(),
        ..report.clone()
    };
    let (held, _) = on_scan_publish(&column, &other_book, &here(1));
    assert_eq!(held.find.hits.len(), 1);
    let typed = type_find(&column, "袋");
    assert!(typed.find.hits.is_empty());
    assert_ne!(typed.find.generation, column.find.generation);
    let late = Scan {
        query: "信".to_string(),
        generation: column.find.generation,
        hits: first,
        ..report
    };
    let (still, _) = on_scan_publish(&typed, &late, &here(1));
    assert!(still.find.hits.is_empty());
    let mut marked = column.clone();
    marked.find.hits = more.clone();
    marked.find.phase = Phase::Done;
    marked.find.seen = 2;
    marked.find.total = 2;
    marked.find.text_units = 2;
    let composing = compose_find(&marked, true);
    let drafted = type_find(&composing, "袋");
    assert_eq!(drafted.find.query, "信");
    assert_eq!(drafted.find.hits.len(), 1);
    let (returned, jump) = find_return(&drafted, &here(1));
    assert!(jump.is_none());
    assert_eq!(returned.find.query, "信");
    let (stepped, jump) = find_return(&compose_find(&returned, false), &here(1));
    assert!(jump.is_none());
    assert_eq!(stepped.find.query, "袋");
    assert!(stepped.find.pending);
    assert!(stepped.find.hits.is_empty());
    let scan = Scan {
        book: "a.epub".to_string(),
        query: "袋".to_string(),
        generation: stepped.find.generation,
        hits: hits_in("我把信放进袋", "袋", 4, "c2.xhtml", IndexKind::Utf16),
        seen: 2,
        total: 2,
        text_units: 2,
        empty_units: 0,
        failed_units: 0,
        done: true,
        nav: 0,
    };
    let late = Scan {
        query: "信".to_string(),
        generation: column.find.generation,
        ..scan.clone()
    };
    let (held, jump) = on_scan_publish(&stepped, &late, &here(1));
    assert!(jump.is_none());
    assert!(held.find.hits.is_empty());
    let (landed, jump) = on_scan_publish(&stepped, &scan, &here(1));
    assert!(jump.is_some());
    assert_eq!(landed.find.hits.len(), 1);
    assert!(landed.find.navigated);
    let (again, jump) = on_scan_publish(&landed, &scan, &here(4));
    assert!(jump.is_none());
    assert_eq!(again.find.hits.len(), 1);
}

#[test]
fn empty_failed_and_unfinished_are_not_zero_results() {
    let column = type_find(
        &Column {
            book: "a.pdf".to_string(),
            ..Column::default()
        },
        "信",
    );
    let base = Scan {
        book: "a.pdf".to_string(),
        query: "信".to_string(),
        generation: column.find.generation,
        hits: Vec::new(),
        seen: 1,
        total: 2,
        text_units: 0,
        empty_units: 1,
        failed_units: 0,
        done: false,
        nav: 0,
    };
    let (column, _) = on_scan_publish(&column, &base, &pdf_page(1));
    assert_eq!(find_line(&column).text, "搜索中 · 已搜 1/2");
    let failed = Scan {
        seen: 2,
        empty_units: 1,
        failed_units: 1,
        done: true,
        ..base.clone()
    };
    let (column, _) = on_scan_publish(&column, &failed, &pdf_page(1));
    let line = find_line(&column);
    assert!(line.retry);
    assert!(line.text.starts_with("查找未完成，可重试"));
    assert!(!line.text.contains("无结果"));
    let mut only_empty = type_find(&Column::default(), "信");
    only_empty.book = "a.pdf".to_string();
    let done = Scan {
        seen: 1,
        total: 1,
        empty_units: 1,
        failed_units: 0,
        done: true,
        generation: only_empty.find.generation,
        ..base
    };
    let (only_empty, _) = on_scan_publish(&only_empty, &done, &pdf_page(1));
    assert_eq!(find_line(&only_empty).text, "没有可搜索的文本");
    let none = type_find(
        &Column {
            book: "a.pdf".to_string(),
            ..Column::default()
        },
        "缺",
    );
    let scanned = Scan {
        book: "a.pdf".to_string(),
        query: "缺".to_string(),
        generation: none.find.generation,
        hits: Vec::new(),
        seen: 1,
        total: 1,
        text_units: 1,
        empty_units: 0,
        failed_units: 0,
        done: true,
        nav: 0,
    };
    let (none, _) = on_scan_publish(&none, &scanned, &pdf_page(1));
    assert_eq!(find_line(&none).text, "无结果 · 已搜全书可用文本");
    let retry = retry_find(&none);
    assert!(retry.find.hits.is_empty());
    assert_eq!(retry.find.phase, Phase::Searching);
    assert_eq!(retry.find.query, "缺");
    assert_ne!(retry.find.generation, none.find.generation);
}

#[test]
fn escape_restores_the_same_editor_and_a_jump_does_not() {
    let ink = MarginInk {
        new_note: NoteField {
            body: "草稿".to_string(),
            composing: false,
            passage: None,
            fingerprint: None,
            notice: String::new(),
        },
        place_book: "a.epub".to_string(),
        place_page: 3,
        place_spine: "c1.xhtml".to_string(),
        ..MarginInk::default()
    };
    let page = live("a.epub", 3);
    let column = Column {
        book: "a.epub".to_string(),
        mode: Mode::Notes,
        ..Column::default()
    };
    let (open, released) = enter_find(&column, &ink, &page);
    assert_eq!(open.mode, Mode::Find);
    assert!(!released.new_note.composing);
    assert_eq!(released.new_note.body, "草稿");
    assert!(open.find.seat.is_some());
    let closed = close_find(&open);
    assert_eq!(closed.column.mode, Mode::Notes);
    let focused = refocus_after_find(&released, closed.seat.as_ref(), &page);
    assert!(focused.focus_new > released.focus_new);
    assert_eq!(focused.new_note.body, "草稿");
    let mut moved = open.clone();
    moved.find.navigated = true;
    let closed = close_find(&moved);
    assert!(closed.seat.is_none());
    let left = refocus_after_find(&released, closed.seat.as_ref(), &page);
    assert_eq!(left.focus_new, released.focus_new);
    let elsewhere = live("a.epub", 4);
    let closed = close_find(&open);
    let skipped = refocus_after_find(&released, closed.seat.as_ref(), &elsewhere);
    assert_eq!(skipped.focus_new, released.focus_new);
    let key = CardKey {
        book: "a.epub".to_string(),
        note_id: 7,
        kind: CardKind::Edit,
    };
    let card = begin_card(&MarginInk::default(), key, "卡内");
    let (open, parked) = enter_marks(&column, &card);
    assert_eq!(open.mode, Mode::Marks);
    assert!(matches!(parked.face, Face::New));
    assert_eq!(parked.drafts[0].body, "卡内");
    let (open, held) = enter_find(&column, &card, &page);
    let closed = close_find(&open);
    let back = restore_after_find(&closed.column, &held, closed.seat.as_ref(), &page);
    assert!(matches!(back.face, Face::Card(_)));
    let mut jumped = open.clone();
    jumped.find.navigated = true;
    let closed = close_find(&jumped);
    let parked = restore_after_find(&closed.column, &held, closed.seat.as_ref(), &page);
    assert!(matches!(parked.face, Face::New));
    assert_eq!(parked.drafts[0].body, "卡内");
    let closed = close_find(&open);
    let other = live("a.epub", 9);
    let parked = restore_after_find(&closed.column, &held, closed.seat.as_ref(), &other);
    assert!(matches!(parked.face, Face::New));
    assert_eq!(parked.drafts[0].body, "卡内");
}

#[test]
fn the_first_jump_records_one_origin() {
    let start = here(2);
    let dest = Place {
        href: "c2.xhtml".to_string(),
        page: 5,
        offset: 8,
    };
    let once = remember_origin(None, &start, &dest);
    assert_eq!(once.as_ref(), Some(&start));
    let again = remember_origin(once.clone(), &dest, &here(9));
    assert_eq!(again, once);
    assert_eq!(remember_origin(None, &start, &start), None);
    let mut column = type_find(
        &Column {
            book: "a.epub".to_string(),
            mode: Mode::Find,
            ..Column::default()
        },
        "信",
    );
    column.find.hits = hits_in("信送到镇上", "信", 5, "c2.xhtml", IndexKind::Utf16);
    column.find.phase = Phase::Done;
    column.find.seen = 1;
    column.find.total = 1;
    column.find.text_units = 1;
    let (next, hit) = find_return(&column, &start);
    assert!(hit.is_some());
    assert!(next.find.navigated);
    let (later, _) = step(&next, true, &dest);
    assert!(later.find.navigated);
    let (returned, jump) = find_return(&compose_find(&column, true), &start);
    assert!(jump.is_none());
    assert!(!returned.find.navigated);
}

pub(super) fn spine() -> Vec<String> {
    (1..=5).map(|n| format!("c{n}.xhtml")).collect()
}

pub(super) fn epub_hits() -> Vec<Hit> {
    let mut hits = hits_in("信在第一章", "信", 1, "c1.xhtml", IndexKind::Utf16);
    hits.extend(hits_in(
        "第五章信甲信乙",
        "信",
        5,
        "c5.xhtml",
        IndexKind::Utf16,
    ));
    hits
}

#[test]
fn epub_next_and_previous_follow_the_spine() {
    let hits = epub_hits();
    assert_eq!(hits[0].page, 1);
    assert_eq!(hits[1].page, 5);
    let column = Column {
        book: "a.epub".to_string(),
        mode: Mode::Find,
        order: spine(),
        find: Find {
            query: "信".to_string(),
            draft: "信".to_string(),
            hits: hits.clone(),
            phase: Phase::Done,
            seen: 5,
            total: 5,
            text_units: 2,
            ..Find::default()
        },
        ..Column::default()
    };
    let chapter5 = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let (forward, hit) = step(&column, true, &chapter5);
    let hit = hit.expect("next");
    assert_eq!(hit.href, "c5.xhtml");
    assert_eq!(hit.start, hits[1].start);
    assert_ne!(hit.href, "c1.xhtml");
    let covered = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: hits[1].start,
    };
    let (again, hit) = find_return(&column, &covered);
    assert_eq!(hit.unwrap().start, hits[1].start);
    assert!(!again.find.navigated);
    let adjacent = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: hits[1].start + 1,
    };
    let (_, hit) = step(&column, true, &adjacent);
    assert_eq!(hit.unwrap().start, hits[2].start);
    let (_, back) = step(&forward, false, &chapter5);
    assert_eq!(back.unwrap().href, "c1.xhtml");
    let (wrapped, _) = step(&forward, true, &chapter5);
    let (wrapped, hit) = step(&wrapped, true, &chapter5);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert_eq!(wrapped.find.index, Some(0));
    let (from_start, hit) = step(&wrapped, false, &chapter5);
    assert_eq!(hit.unwrap().start, hits[2].start);
    assert_eq!(from_start.find.index, Some(2));
    assert!(pending_hit(&spine(), &hits[..1], &chapter5, false).is_none());
    assert_eq!(pending_hit(&spine(), &hits, &chapter5, false), Some(1));
    assert_eq!(pending_hit(&spine(), &hits[..1], &chapter5, true), Some(0));
    let pdf_here = Place {
        href: String::new(),
        page: 3,
        offset: 0,
    };
    let pdf_hits = vec![
        hits_in("信", "信", 1, "", IndexKind::Chars)[0].clone(),
        hits_in("信", "信", 3, "", IndexKind::Chars)[0].clone(),
    ];
    let pdf = Column {
        book: "a.pdf".to_string(),
        mode: Mode::Find,
        find: Find {
            query: "信".to_string(),
            draft: "信".to_string(),
            hits: pdf_hits,
            phase: Phase::Done,
            ..Find::default()
        },
        ..Column::default()
    };
    let (_, hit) = step(&pdf, true, &pdf_here);
    assert_eq!(hit.unwrap().page, 3);
}

/// The stage publishes one chapter at a time. The column, the pending
/// jump, and the next step have to use that same coverage. A hit in an
/// earlier chapter does not select, navigate, or wrap while the scan
/// has not reached the reader.
#[test]
fn a_partial_publish_does_not_select_before_the_reader() {
    let here = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let seat = EditorSeat {
        book: "a.epub".to_string(),
        page: 1,
        href: "c5.xhtml".to_string(),
        kind: SeatKind::New,
    };
    let column = Column {
        book: "a.epub".to_string(),
        mode: Mode::Find,
        order: spine(),
        find: Find {
            query: "信".to_string(),
            draft: "信".to_string(),
            pending: true,
            origin: here.clone(),
            phase: Phase::Searching,
            seat: Some(seat),
            ..Find::default()
        },
        ..Column::default()
    };
    let early = epub_hits().into_iter().take(1).collect::<Vec<_>>();
    let partial = Scan {
        book: "a.epub".to_string(),
        query: "信".to_string(),
        generation: 0,
        hits: early.clone(),
        seen: 1,
        total: 5,
        text_units: 1,
        empty_units: 0,
        failed_units: 0,
        done: false,
        nav: 0,
    };
    let (column, hit) = on_scan_publish(&column, &partial, &here);
    assert!(hit.is_none());
    assert!(column.find.index.is_none());
    assert!(!column.find.navigated);
    assert!(column.find.pending);
    assert!(pending_hit(&spine(), &early, &here, false).is_none());
    let (stepped, hit) = step(&column, true, &here);
    assert!(hit.is_none());
    assert!(stepped.find.index.is_none());
    assert!(!stepped.find.navigated);
    let closed = close_find(&stepped);
    assert!(closed.seat.is_some());

    let (back, hit) = step(&column, false, &here);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert!(back.find.navigated);
    let (back_again, hit) = step(&back, false, &here);
    assert!(hit.is_none());
    assert_eq!(back_again.find.index, Some(0));

    let all = epub_hits();
    let crossing = Scan {
        book: "a.epub".to_string(),
        query: "信".to_string(),
        generation: 0,
        hits: all.clone(),
        seen: 4,
        total: 5,
        text_units: 2,
        empty_units: 2,
        failed_units: 0,
        done: false,
        nav: 0,
    };
    let (column, hit) = on_scan_publish(&column, &crossing, &here);
    let hit = hit.expect("chapter 5 is on the page");
    assert_eq!(hit.href, "c5.xhtml");
    assert_eq!(column.find.index, pending_hit(&spine(), &all, &here, false));
    assert_ne!(column.find.index, Some(0));
    assert!(column.find.navigated);
    assert!(!column.find.pending);
    let (next, hit) = step(&column, true, &here);
    assert_eq!(hit.unwrap().href, "c5.xhtml");
    assert_eq!(next.find.index, Some(column.find.index.unwrap() + 1));
    let closed = close_find(&column);
    assert!(closed.seat.is_none());

    let finished_early = Scan {
        hits: early.clone(),
        seen: 5,
        total: 5,
        done: true,
        ..partial
    };
    let fresh = Column {
        find: Find {
            pending: true,
            origin: here.clone(),
            phase: Phase::Searching,
            seat: Some(EditorSeat {
                book: "a.epub".to_string(),
                page: 1,
                href: "c5.xhtml".to_string(),
                kind: SeatKind::New,
            }),
            query: "信".to_string(),
            draft: "信".to_string(),
            ..Find::default()
        },
        ..column.clone()
    };
    let (done, hit) = on_scan_publish(&fresh, &finished_early, &here);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert_eq!(done.find.index, Some(0));
    assert!(done.find.navigated);
    assert_eq!(pending_hit(&spine(), &early, &here, true), Some(0));
    assert!(close_find(&done).seat.is_none());
}
