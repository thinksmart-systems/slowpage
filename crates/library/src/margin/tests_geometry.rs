use super::tests_layout::{field_of, sample_selection, shown};
use super::*;

pub(super) fn line(top: f64, right: f64) -> LineBox {
    LineBox {
        top,
        height: 28.0,
        highlight_right: right,
        text_right: right,
    }
}

pub(super) fn card(id: i64, top: f64, right: f64) -> CardIn {
    CardIn {
        id,
        line: line(top, right),
        collapsed_h: 52.0,
        hover_h: 80.0,
        selected_h: 120.0,
    }
}

pub(super) fn focus_none() -> Focus {
    Focus {
        hover: None,
        selected: None,
    }
}

#[test]
fn a_wrapped_highlight_uses_the_first_line_end() {
    let quads = [
        Quad {
            x: 972.0,
            y: 280.0,
            w: 164.0,
            h: 20.0,
        },
        Quad {
            x: 56.0,
            y: 308.0,
            w: 36.0,
            h: 20.0,
        },
    ];
    let line = first_line(&quads, 1136.0).unwrap();
    assert!((line.top - 280.0).abs() < 0.01);
    assert!((line.highlight_right - 1136.0).abs() < 0.01);
    assert!((connector_x(line.highlight_right, line.text_right) - 1136.0).abs() < 0.01);
    assert!(line.highlight_right > 200.0);
}

#[test]
fn following_glyphs_on_the_same_line_push_the_start_past_the_words() {
    let quads = [Quad {
        x: 94.0,
        y: 140.0,
        w: 205.0,
        h: 20.0,
    }];
    let line = first_line(&quads, 1110.0).unwrap();
    assert!((line.highlight_right - 299.0).abs() < 0.01);
    assert!((line.text_right - 1110.0).abs() < 0.01);
}

#[test]
fn rest_has_no_connector_and_cards_share_their_tops_with_the_lines() {
    let scene = place(
        &[card(1, 100.0, 400.0), card(2, 200.0, 400.0)],
        focus_none(),
        900.0,
        1200.0,
        0.0,
    );
    assert!(scene.cards.iter().all(|card| card.segments.is_empty()));
    assert!((scene.cards[0].y - 100.0).abs() < 0.01);
    assert!((scene.cards[1].y - 200.0).abs() < 0.01);
    assert!((scene.cards[0].x - 1216.0).abs() < 0.01);
    assert!((scene.cards[0].h - 52.0).abs() < 0.01);
}

#[test]
fn crowded_cards_leave_eight_points_and_the_selected_card_returns() {
    let cards = [
        card(1, 100.0, 400.0),
        card(2, 110.0, 400.0),
        card(3, 120.0, 400.0),
    ];
    let scene = place(
        &cards,
        Focus {
            hover: None,
            selected: Some(2),
        },
        900.0,
        1200.0,
        0.0,
    );
    let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
    assert!((selected.y - 110.0).abs() < 0.01);
    assert!(selected.open);
    assert!(!selected.segments.is_empty());
    let above = scene.cards.iter().find(|card| card.id == 1).unwrap();
    assert!((above.y + above.h + GAP - selected.y).abs() < 0.01);
    let below = scene.cards.iter().find(|card| card.id == 3).unwrap();
    assert!(below.y >= selected.y + selected.h + GAP - 0.01);
}

#[test]
fn a_selected_connector_starts_at_the_line_end_and_does_not_run_left() {
    let mut card = card(1, 280.0, 1136.0);
    card.line.text_right = 1136.0;
    let scene = place(
        &[card],
        Focus {
            hover: None,
            selected: Some(1),
        },
        900.0,
        1200.0,
        0.0,
    );
    let seg = &scene.cards[0].segments[0];
    assert!((seg.x - 1136.0).abs() < 0.01);
    assert!(seg.x > 200.0);
    assert!(!seg.fade);
    assert!((seg.y + 0.5 - (280.0 + 14.0)).abs() < 0.01);
}

#[test]
fn hover_is_faded_and_collapsed_until_then() {
    let scene = place(
        &[card(1, 140.0, 1110.0)],
        Focus {
            hover: Some(1),
            selected: None,
        },
        900.0,
        1200.0,
        0.0,
    );
    assert!(scene.cards[0].open);
    assert!((scene.cards[0].h - 80.0).abs() < 0.01);
    assert!(scene.cards[0].segments[0].fade);
}

#[test]
fn scrolling_off_the_line_hides_the_connector_and_scrolling_back_restores_it() {
    let mut tall = card(1, 100.0, 400.0);
    tall.selected_h = 900.0;
    let cards = [tall];
    let away = place(
        &cards,
        Focus {
            hover: None,
            selected: Some(1),
        },
        900.0,
        1200.0,
        40.0,
    );
    assert!(away.cards[0].segments.is_empty());
    assert!((away.cards[0].y - 60.0).abs() < 0.01);
    let back = place(
        &cards,
        Focus {
            hover: None,
            selected: Some(1),
        },
        900.0,
        1200.0,
        0.0,
    );
    assert!(!back.cards[0].segments.is_empty());
    assert!((back.cards[0].y - 100.0).abs() < 0.01);
}

#[test]
fn a_card_taller_than_the_band_stays_above_the_composer_and_its_end_is_reachable() {
    let mut tall = card(1, 100.0, 400.0);
    tall.selected_h = 2000.0;
    let scene = place(
        &[tall],
        Focus {
            hover: None,
            selected: Some(1),
        },
        900.0,
        1200.0,
        f64::MAX,
    );
    let bottom = band_bottom(900.0);
    assert!((scene.scroll - scene.scroll_max).abs() < 0.01);
    let card = &scene.cards[0];
    assert!((card.y + card.h - (bottom - GAP)).abs() < 0.01);
    assert!(card.y + card.h <= bottom + 0.01);
    assert!(card.h > bottom - BAND_TOP);
}

#[test]
fn a_line_in_the_composer_band_parks_the_card_eight_points_above_it() {
    let bottom = band_bottom(528.0);
    let scene = place(
        &[card(1, bottom + 4.0, 200.0)],
        focus_none(),
        528.0,
        338.0,
        0.0,
    );
    let card = &scene.cards[0];
    assert!((card.y + card.h - (bottom - GAP)).abs() < 0.01);
    assert!(card.segments.is_empty());
}

#[test]
fn a_line_in_the_header_parks_the_card_at_the_band_top() {
    let scene = place(&[card(1, 10.0, 200.0)], focus_none(), 900.0, 1200.0, 0.0);
    assert!((scene.cards[0].y - BAND_TOP).abs() < 0.01);
}

#[test]
fn a_turn_keeps_the_departing_page_until_it_lands() {
    let mut hold = Hold {
        book: "a.epub".into(),
        page: 3,
        scroll: 20.0,
        selected: Some(7),
        ..Hold::new()
    };
    let moving = LivePage {
        book: "a.epub".into(),
        spine: String::new(),
        page: 4,
        page_w: 600.0,
        page_h: 800.0,
        moving: true,
    };
    hold = reconcile(&hold, &moving);
    assert_eq!(hold.page, 3);
    assert!(hold.moving);
    assert!((hold.scroll - 20.0).abs() < 0.01);
    let landed = LivePage {
        moving: false,
        page: 4,
        ..moving
    };
    hold = reconcile(&hold, &landed);
    assert_eq!(hold.page, 4);
    assert!(!hold.moving);
    assert_eq!(hold.scroll, 0.0);
    assert_eq!(hold.selected, None);
}

#[test]
fn another_book_does_not_keep_the_previous_page() {
    let hold = Hold {
        book: "a.epub".into(),
        page: 3,
        selected: Some(1),
        ..Hold::new()
    };
    let next = reconcile(
        &hold,
        &LivePage {
            book: "b.pdf".into(),
            spine: String::new(),
            page: 1,
            page_w: 100.0,
            page_h: 100.0,
            moving: false,
        },
    );
    assert_eq!(next.book, "b.pdf");
    assert_eq!(next.page, 1);
    assert_eq!(next.selected, None);
}

#[test]
fn the_same_column_in_another_chapter_stays_on_its_spine() {
    let path = std::env::temp_dir().join(format!("margin-spine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("annotations.sqlite");
    let live = LiveBook {
        book: "/books/a.epub".into(),
        gen: 3,
    };
    let mut one = sample_selection();
    one.book = live.book.clone();
    one.gen = live.gen;
    one.page = 1;
    one.spine = "ch1.xhtml".into();
    one.text = "甲".into();
    one.start = 0;
    one.end = 1;
    let mut two = one.clone();
    two.spine = "ch2.xhtml".into();
    two.text = "乙".into();
    let first = passage_from(one).unwrap();
    let second = passage_from(two).unwrap();
    let saved = on_return(
        ReturnKind::Key,
        &field_of(first.clone(), "一"),
        "一",
        &shown(&live, &first),
        &file,
    );
    assert!(saved.body.is_empty());
    let saved = on_return(
        ReturnKind::Key,
        &field_of(second.clone(), "二"),
        "二",
        &shown(&live, &second),
        &file,
    );
    assert!(saved.body.is_empty());
    let notes = Notes::open(&file).unwrap();
    let chapter = notes.list(&live.book, 1, "ch1.xhtml").unwrap();
    assert_eq!(chapter.len(), 1);
    assert_eq!(chapter[0].body, "一");
    assert_eq!(chapter[0].passage, "甲");
    let other = notes.list(&live.book, 1, "ch2.xhtml").unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].body, "二");
    drop(notes);
    let reopened = Notes::open(&file).unwrap();
    assert_eq!(
        reopened.list(&live.book, 1, "ch1.xhtml").unwrap()[0].body,
        "一"
    );
    let hold = Hold {
        book: live.book.clone(),
        spine: "ch1.xhtml".into(),
        page: 1,
        selected: Some(chapter[0].id),
        ..Hold::new()
    };
    let next = reconcile(
        &hold,
        &LivePage {
            book: live.book,
            spine: "ch2.xhtml".into(),
            page: 1,
            page_w: 400.0,
            page_h: 600.0,
            moving: false,
        },
    );
    assert_eq!(next.spine, "ch2.xhtml");
    assert_eq!(next.page, 1);
    assert_eq!(next.selected, None);
    let _ = std::fs::remove_dir_all(&path);
}

#[test]
fn notes_stay_inside_one_book_and_survive_reopen() {
    let dir = std::env::temp_dir().join(format!("margin-notes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let id = {
        let notes = Notes::open(&path).unwrap();
        let id = notes
            .insert(&NewNote {
                book: "a.epub".into(),
                page: 2,
                spine: "chapter.xhtml".into(),
                start: 10,
                end: 24,
                passage: "four or five".into(),
                body: "a reader note".into(),
                author: "读者".into(),
                quads: vec![Quad {
                    x: 10.0,
                    y: 20.0,
                    w: 30.0,
                    h: 8.0,
                }],
                text_right: 80.0,
            })
            .unwrap();
        notes.reply(id, "a stored reply").unwrap();
        notes
            .insert(&NewNote {
                book: "b.epub".into(),
                page: 2,
                spine: String::new(),
                start: 0,
                end: 4,
                passage: "other".into(),
                body: "other book".into(),
                author: "读者".into(),
                quads: vec![],
                text_right: 0.0,
            })
            .unwrap();
        assert!(notes.list("a.epub", 1, "chapter.xhtml").unwrap().is_empty());
        assert_eq!(notes.list("a.epub", 2, "chapter.xhtml").unwrap().len(), 1);
        assert!(notes.list("a.epub", 2, "other.xhtml").unwrap().is_empty());
        assert_eq!(notes.list("b.epub", 2, "").unwrap()[0].body, "other book");
        id
    };
    let notes = Notes::open(&path).unwrap();
    let stored = notes.list("a.epub", 2, "chapter.xhtml").unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id, id);
    assert_eq!(stored[0].replies, vec!["a stored reply".to_string()]);
    assert!((stored[0].quads[0].x - 10.0).abs() < 0.01);
    assert!(notes.reply(id + 50, "missing").is_err());
    assert!(notes
        .insert(&NewNote {
            book: String::new(),
            page: 1,
            spine: String::new(),
            start: 0,
            end: 0,
            passage: String::new(),
            body: String::new(),
            author: String::new(),
            quads: vec![],
            text_right: 0.0,
        })
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mapped_quads_follow_the_page_fit_and_a_zero_scale_draws_nothing() {
    let notes = [StoredNote {
        id: 4,
        page: 1,
        spine: String::new(),
        start: 0,
        end: 3,
        passage: "ink".into(),
        body: "note".into(),
        author: "读者".into(),
        quads: vec![Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }],
        text_right: 90.0,
        order: None,
        unresolved: false,
        replies: vec!["reply".into()],
        reply_records: Vec::new(),
    }];
    let fit = Fit {
        origin_x: 100.0,
        origin_y: 40.0,
        scale: 2.0,
    };
    let cards = cards_from(&notes, fit);
    assert_eq!(cards.len(), 1);
    assert!((cards[0].line.top - 80.0).abs() < 0.01);
    assert!((cards[0].line.highlight_right - 180.0).abs() < 0.01);
    assert!((cards[0].line.text_right - 280.0).abs() < 0.01);
    assert!(cards[0].selected_h > cards[0].hover_h);
    assert!(cards_from(&notes, Fit { scale: 0.0, ..fit }).is_empty());
}

#[test]
fn an_empty_body_measures_the_passage() {
    let passage = "word ".repeat(80);
    let notes = [StoredNote {
        id: 1,
        page: 1,
        spine: String::new(),
        start: 0,
        end: 4,
        passage: passage.clone(),
        body: String::new(),
        author: "读者".into(),
        quads: vec![Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }],
        text_right: 40.0,
        order: None,
        unresolved: false,
        replies: Vec::new(),
        reply_records: Vec::new(),
    }];
    let cards = cards_from(
        &notes,
        Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
        },
    );
    assert_eq!(cards.len(), 1);
    assert!((cards[0].hover_h - open_height(&passage, &[])).abs() < 0.01);
    assert!(cards[0].hover_h > open_height("", &[]));
}

#[test]
fn an_open_card_keeps_a_spare_line() {
    let tight = PAD_Y + LINE_H + LINE_H + PAD_Y;
    assert!(open_height("a", &[]) >= tight + LINE_H);
}

#[test]
fn a_note_without_quads_draws_nothing() {
    let notes = [StoredNote {
        id: 1,
        page: 1,
        spine: String::new(),
        start: 0,
        end: 0,
        passage: "a".into(),
        body: "b".into(),
        author: "读者".into(),
        quads: Vec::new(),
        text_right: 10.0,
        order: None,
        unresolved: false,
        replies: Vec::new(),
        reply_records: Vec::new(),
    }];
    let fit = Fit {
        origin_x: 0.0,
        origin_y: 0.0,
        scale: 1.0,
    };
    assert!(cards_from(&notes, fit).is_empty());
}

#[test]
fn a_selected_card_in_the_header_returns_to_the_band_top() {
    let scene = place(
        &[card(1, 10.0, 200.0), card(2, 20.0, 200.0)],
        Focus {
            hover: None,
            selected: Some(2),
        },
        900.0,
        1200.0,
        0.0,
    );
    let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
    assert!((selected.y - BAND_TOP).abs() < 0.01);
    assert!(selected.segments.iter().all(|seg| seg.x + 0.01 >= 200.0));
}

#[test]
fn a_selected_card_in_the_composer_band_returns_above_it() {
    let bottom = band_bottom(528.0);
    let mut tall = card(1, 80.0, 200.0);
    tall.collapsed_h = 400.0;
    let scene = place(
        &[tall, card(2, bottom + 4.0, 200.0)],
        Focus {
            hover: None,
            selected: Some(2),
        },
        528.0,
        338.0,
        0.0,
    );
    let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
    assert!((selected.y + selected.h - (bottom - GAP)).abs() < 0.01);
    assert!(selected.y + selected.h <= bottom + 0.01);
}

#[test]
fn a_reopened_wrap_keeps_the_first_line() {
    let path = std::env::temp_dir().join(format!("margin-wrap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("annotations.sqlite");
    let notes = Notes::open(&file).unwrap();
    notes
        .insert(&NewNote {
            book: "book".into(),
            page: 1,
            spine: String::new(),
            start: 0,
            end: 8,
            passage: "four or five thousand a year".into(),
            body: "note".into(),
            author: "读者".into(),
            quads: vec![
                Quad {
                    x: 972.0,
                    y: 280.0,
                    w: 164.0,
                    h: 20.0,
                },
                Quad {
                    x: 56.0,
                    y: 308.0,
                    w: 36.0,
                    h: 20.0,
                },
            ],
            text_right: 1136.0,
        })
        .unwrap();
    drop(notes);
    let notes = Notes::open(&file).unwrap();
    let stored = notes.list("book", 1, "").unwrap();
    let cards = cards_from(
        &stored,
        Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
        },
    );
    assert_eq!(cards.len(), 1);
    assert!((cards[0].line.highlight_right - 1136.0).abs() < 0.01);
    assert!((cards[0].line.top - 280.0).abs() < 0.01);
    let scene = place(
        &cards,
        Focus {
            hover: None,
            selected: Some(stored[0].id),
        },
        900.0,
        1400.0,
        0.0,
    );
    let seg = &scene.cards[0].segments[0];
    assert!((seg.x - 1136.0).abs() < 0.01);
    assert!(seg.x > 56.0);
    let _ = std::fs::remove_dir_all(path);
}
