use super::form;
use super::visit::{self, PlaceFile, Surface, WheelStep};
use super::{apply_leave, launch::uses_shell};
use nsh_core::element::reactive::signal;

struct Sent(std::cell::RefCell<Vec<(String, bool)>>);

impl form::StageCommand for Sent {
    fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
        self.0
            .borrow_mut()
            .push((name.to_string(), args.as_bool().expect("immersive")));
    }
}

#[test]
fn only_a_forced_fixture_without_an_explicit_file_uses_the_spike_window() {
    assert!(uses_shell(false, false));
    assert!(!uses_shell(false, true));
    assert!(uses_shell(true, true));
    assert!(uses_shell(true, false));
}

#[test]
fn an_explicit_file_resumes_only_its_own_stored_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    super::settings::record_open(&path, "a.epub", 4, Some(10), 1).unwrap();
    assert_eq!(super::settings::resume_page(&path, "a.epub"), 4);
    assert_eq!(super::settings::resume_page(&path, "b.epub"), 1);
}

#[test]
fn direct_files_use_the_reader_wheel_until_returning_to_the_shelf() {
    let shell = uses_shell(true, false);
    let wheel = |margin| visit::wheel_step(margin, visit::wheel_scrolls_shelf(shell));
    visit::publish_surface(Surface::Reading);
    assert_eq!(wheel(false), WheelStep::Page);
    assert_eq!(wheel(true), WheelStep::Margin);
    visit::publish_surface(Surface::Library);
    assert_eq!(wheel(false), WheelStep::Shelf);
}

#[test]
fn immersive_reading_keeps_the_page_across_escape_resize_and_fullscreen() {
    let prior_margin = form::margin_shown();
    let prior_immersive = form::immersive_on();
    let prior_surface = visit::on_library();
    let dir = std::env::temp_dir().join(format!("superreader-immersive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/field.pdf";
    struct Clean {
        dir: std::path::PathBuf,
        margin: bool,
        immersive: bool,
        library: bool,
    }
    impl Drop for Clean {
        fn drop(&mut self) {
            form::publish_margin(self.margin);
            form::publish_immersive(self.immersive);
            crate::ease::settle(self.immersive, self.margin);
            visit::publish_surface(if self.library {
                Surface::Library
            } else {
                Surface::Reading
            });
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    let _clean = Clean {
        dir: dir.clone(),
        margin: prior_margin,
        immersive: prior_immersive,
        library: prior_surface,
    };

    let chord = nsh_core::desktop::Shortcut::parse(super::IMMERSIVE_KEY, true).unwrap();
    assert!(chord.ctrl && chord.meta && !chord.alt && !chord.shift);
    assert_eq!(chord.key, nsh_core::desktop::Key::Char('i'));
    let _menu = nsh_core::element::desktop::MenuItem::new("Immersive Reading")
        .shortcut(super::IMMERSIVE_KEY);

    crate::settings::record_open(&file, book, 4, Some(80), 1).unwrap();
    crate::settings::record_progress(&file, book, 4, Some(80), 12, "ch.xhtml").unwrap();
    form::publish_margin(false);
    form::publish_immersive(false);

    let runtime = nsh_core::element::reactive::Runtime::default();
    let _entered = runtime.enter();
    let (owner, _) = nsh_core::element::reactive::create_root(|| {
        let sent = Sent(std::cell::RefCell::new(Vec::new()));
        let toggle =
            |form: &nsh_core::element::reactive::Signal<form::Form>,
             visit: &nsh_core::element::reactive::Signal<visit::Visit>| {
                form::apply_immersive(form, visit.get().surface == Surface::Reading, false, &sent)
            };
        let shelf = signal(visit::Visit::shelf());
        let form = signal(form::Form::PageAndPanel {
            sidebar: form::Presence::Hidden,
            margin: form::Presence::Hidden,
        });
        assert_eq!(toggle(&form, &shelf), None);
        assert!(matches!(
            form.get(),
            form::Form::PageAndPanel {
                margin: form::Presence::Hidden,
                ..
            }
        ));
        assert!(!form::immersive_on());
        assert_eq!(crate::settings::resume_page(&file, book), 4);
        assert_eq!(crate::settings::resume_offset(&file, book), 12);

        let visit = signal(visit::open_cover(&visit::Visit::shelf(), book, 4));
        assert_eq!(toggle(&form, &visit), Some(true));
        assert_eq!(form.get(), form::Form::Immersive);
        assert!(form::immersive_on());
        assert!(!form::margin_chrome(form.get()));
        assert_eq!(form::card_radius(true), 0.0);
        assert_eq!(form::card_radius(false), crate::tokens::CARD_RADIUS);

        let drawn =
            |w: f64, h: f64| form::page_frame(w, h, form::margin_shown(), form::immersive_on());
        assert_eq!(
            drawn(818.0, 800.0).card,
            form::Rect {
                x: 0.0,
                y: 0.0,
                w: 818.0,
                h: 800.0
            }
        );
        assert!(drawn(818.0, 800.0).margin.is_none());
        assert!(!drawn(818.0, 800.0).covers);
        assert_eq!(drawn(817.0, 800.0).card.w, 817.0);
        assert_eq!(
            drawn(1440.0, 900.0).card,
            form::Rect {
                x: 0.0,
                y: 0.0,
                w: 1440.0,
                h: 900.0
            }
        );

        let library = form::LibraryIn {
            jackets: false,
            empty: true,
            book_count: 0,
            counts: form::LibraryCounts {
                all: 0,
                reading: 0,
                want: 0,
                done: 0,
                pdf: 0,
                notes: 0,
            },
            sources: Vec::new(),
            selected: form::SelectId::AllBooks,
            continue_reading: Vec::new(),
            covers: Vec::new(),
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        };
        for (width, height, top) in [(900.0, 700.0, 28.0), (1440.0, 900.0, 0.0)] {
            let placed = form::place(
                &form::PlaceIn {
                    form: form.get(),
                    window: form::Window { width, height },
                    chrome: crate::tokens::ChromeIn {
                        lights: true,
                        bar: 92.0,
                        top,
                    },
                },
                &library,
            );
            assert!(!placed.gray);
            assert!(placed.sidebar.is_none());
            assert!(placed.chat.is_none());
            let form::CardBox::Placed {
                rect,
                radius,
                shadow,
            } = placed.card
            else {
                panic!("card");
            };
            assert_eq!((rect.x, rect.y, rect.w, rect.h), (0.0, 0.0, width, height));
            assert_eq!(radius, 0.0);
            assert!(!shadow);
        }
        assert_eq!(crate::reading::title_alpha(0), 1.0);
        assert_eq!(crate::reading::title_alpha(900), 0.0);

        let mut reader = visit::Reader::default();
        let store = crate::settings::SettingsBook { file: &file, book };
        visit::open_resume(&mut reader, &store);
        let mut enter_tick = visit::FrameTick::new(false, true, true, true, true, false);
        enter_tick.shown = 4;
        enter_tick.pages = 20;
        enter_tick.pages_known = true;
        assert_eq!(
            visit::place_step(false, true, true),
            visit::PlaceStep::Cancel { reflow: true }
        );
        assert_eq!(
            visit::layout_frame(&mut reader, enter_tick).draw,
            visit::Draw::Move { reveal: Some(12) }
        );
        let mut resize_tick = visit::FrameTick::new(false, true, false, true, true, false);
        resize_tick.shown = 4;
        resize_tick.pages = 20;
        resize_tick.pages_known = true;
        assert_eq!(
            visit::layout_frame(&mut reader, resize_tick).draw,
            visit::Draw::Move { reveal: Some(12) }
        );
        assert!(visit::landed_progress(4, 12, 4).is_none());
        assert_eq!(store.resume().page, 4);
        assert_eq!(store.resume().offset, 12);

        form::show_reading(&form);
        assert!(form::immersive_on());
        assert_eq!(form.get(), form::Form::Immersive);
        assert!(crate::ease::immersive_landed());
        assert_eq!(store.resume().page, 4);

        assert_eq!(toggle(&form, &visit), Some(false));
        assert!(matches!(
            form.get(),
            form::Form::PageAndPanel {
                sidebar: form::Presence::Hidden,
                margin: form::Presence::Shown,
            }
        ));
        assert!(form::margin_shown());
        assert_eq!(toggle(&form, &visit), Some(true));
        assert_eq!(form.get(), form::Form::Immersive);
        assert_eq!(store.resume().page, 4);
        assert_eq!(store.resume().offset, 12);

        let hit = |width: f64, height: f64, x_at: f64| {
            let frame = form::stage_card(width, height, true);
            let (x, y, w, h) = spike_report::fitted_pdf_page(
                frame.card.x,
                frame.card.y,
                frame.card.w,
                frame.card.h,
                612.0,
                792.0,
            );
            let point = x + w * x_at;
            let immersive = visit::page_edge(point, y + h / 2.0, x, y, w, h);
            let old = form::reading_frame(width, height, 0.0, 0.0, true);
            let (ox, oy, ow, oh) = spike_report::fitted_pdf_page(
                old.card.x, old.card.y, old.card.w, old.card.h, 612.0, 792.0,
            );
            let (ox, spanned) = form::visible_page_span(ox, ow, &old);
            let stale = visit::page_edge(point, y + h / 2.0, ox, oy, spanned, oh);
            (frame, immersive, stale)
        };
        let (wide, wide_edge, wide_stale) = hit(900.0, 700.0, 0.9);
        assert_eq!(
            wide.card,
            form::Rect {
                x: 0.0,
                y: 0.0,
                w: 900.0,
                h: 700.0
            }
        );
        assert_eq!(wide_edge, visit::PageEdge::Forward);
        assert_eq!(wide_stale, visit::PageEdge::None);
        let (narrow, narrow_edge, narrow_stale) = hit(700.0, 800.0, 0.9);
        assert_eq!(narrow.card.w, 700.0);
        assert_eq!(narrow_edge, visit::PageEdge::Forward);
        assert_eq!(narrow_stale, visit::PageEdge::None);
        let bare = form::stage_card(900.0, 700.0, false);
        assert!((bare.card.x - crate::tokens::INSET).abs() < 0.01);
        assert!((bare.card.w - (900.0 - crate::tokens::INSET * 2.0)).abs() < 0.01);

        assert_eq!(
            apply_leave(
                &visit,
                &form,
                &signal(spike_library::margin::MarginInk::default()),
                visit::LeaveKey::Back,
                &sent,
            ),
            None
        );
        assert_eq!(form.get(), form::launch());
        assert_eq!(visit.get().surface, Surface::Library);
        crate::commit_visit(&visit, visit::open_cover(&visit.get(), book, 4));
        form::show_reading(&form);
        assert_eq!(form.get(), form::Form::Immersive);
        assert_eq!(visit.get().page, 4);

        assert_eq!(
            apply_leave(
                &visit,
                &form,
                &signal(spike_library::margin::MarginInk::default()),
                visit::LeaveKey::Escape,
                &sent,
            ),
            Some(false)
        );
        assert!(matches!(
            form.get(),
            form::Form::PageAndPanel {
                sidebar: form::Presence::Hidden,
                margin: form::Presence::Shown,
            }
        ));
        assert!(!form::immersive_on());
        assert!(form::margin_chrome(form.get()));
        assert_eq!(visit.get().surface, Surface::Reading);
        assert_eq!(visit.get().page, 4);
        crate::ease::advance(crate::ease::EASE_MS);
        let column = drawn(818.0, 800.0);
        let hidden = form::page_frame(818.0, 800.0, false, false);
        assert!((hidden.card.w - column.card.w - form::MARGIN_W).abs() < 0.1);
        assert!(!column.covers);
        let covered = drawn(817.0, 800.0);
        let covered_hidden = form::page_frame(817.0, 800.0, false, false);
        assert_eq!(covered.card, covered_hidden.card);
        assert!(covered.covers);
        let reopened = crate::settings::SettingsBook { file: &file, book };
        assert_eq!(reopened.resume().page, 4);
        assert_eq!(reopened.resume().offset, 12);

        assert_eq!(
            apply_leave(
                &visit,
                &form,
                &signal(spike_library::margin::MarginInk::default()),
                visit::LeaveKey::Escape,
                &sent,
            ),
            None
        );
        assert_eq!(visit.get().surface, Surface::Library);
        assert_eq!(form.get(), form::launch());
        assert!(!form::immersive_on());
        assert_eq!(toggle(&form, &visit), None);
        assert_eq!(form.get(), form::launch());
        assert_eq!(reopened.resume().page, 4);

        let visit = signal(visit::open_cover(&visit::Visit::shelf(), book, 4));
        form.set(form::Form::PageAndPanel {
            sidebar: form::Presence::Hidden,
            margin: form::Presence::Shown,
        });
        assert_eq!(toggle(&form, &visit), Some(true));
        assert_eq!(
            form::step(form.get(), form::Command::ToggleSidebar),
            form::Form::Immersive
        );
        assert_eq!(
            form::step(form.get(), form::Command::TogglePanel),
            form::Form::Immersive
        );
        assert_eq!(reopened.resume().page, 4);
        assert_eq!(reopened.resume().offset, 12);
        assert_eq!(
            sent.0.borrow().as_slice(),
            [
                ("immersive".to_string(), true),
                ("immersive".to_string(), false),
                ("immersive".to_string(), true),
                ("immersive".to_string(), false),
                ("immersive".to_string(), true),
            ]
        );
    });
    owner.dispose();
}

#[test]
fn a_closed_drawer_or_the_shelf_ends_composition_and_return_saves() {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
        }
    }
    let restore = Restore(std::env::var("SUPERREADER_SUPPORT_DIR").ok());
    let prior_margin = form::margin_shown();
    let prior_immersive = form::immersive_on();
    let prior_surface = visit::on_library();
    let prior_scroll = form::shelf_scroll();
    struct Clean {
        margin: bool,
        immersive: bool,
        library: bool,
        scroll: f32,
    }
    impl Drop for Clean {
        fn drop(&mut self) {
            form::publish_margin(self.margin);
            form::publish_immersive(self.immersive);
            crate::ease::settle(self.immersive, self.margin);
            visit::publish_surface(if self.library {
                Surface::Library
            } else {
                Surface::Reading
            });
            form::restore_shelf_scroll(self.scroll);
        }
    }
    let _clean = Clean {
        margin: prior_margin,
        immersive: prior_immersive,
        library: prior_surface,
        scroll: prior_scroll,
    };
    let dir = std::env::temp_dir().join(format!("margin-leave-shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    let passage = spike_library::margin::Passage {
        book: "/books/a.pdf".into(),
        gen: 1,
        page: 4,
        spine: String::new(),
        start: 0,
        end: 3,
        text: "ink".into(),
        quads: vec![spike_library::margin::Quad {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }],
        text_right: 8.0,
    };
    let id = spike_library::margin::Notes::open(&dir.join("annotations.sqlite"))
        .unwrap()
        .insert(&spike_library::margin::NewNote {
            book: passage.book.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            start: passage.start,
            end: passage.end,
            passage: passage.text.clone(),
            body: "旧批注".into(),
            author: "读者".into(),
            quads: passage.quads.clone(),
            text_right: passage.text_right,
        })
        .unwrap();
    let visible = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        },
        page: passage.page,
        spine: passage.spine.clone(),
        moving: false,
    };
    let mut ink = spike_library::margin::retarget(
        &spike_library::margin::MarginInk::default(),
        &passage.book,
        "",
        passage.page,
    );
    ink.new_note.body = "还在".into();
    ink.new_note.passage = Some(passage.clone());
    ink.new_note.composing = true;
    let blocked = form::commit_ink(&ink, "还在", &visible);
    assert!(blocked.new_note.composing);
    assert_eq!(blocked.new_note.body, "还在");
    assert_eq!(
        spike_library::margin::Notes::open(&dir.join("annotations.sqlite"))
            .unwrap()
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap()
            .len(),
        1
    );
    let hidden = form::Form::PageAndPanel {
        sidebar: form::Presence::Hidden,
        margin: form::Presence::Hidden,
    };
    let (shown, held) = form::press_margin_toggle(hidden, &blocked);
    assert!(form::margin_column_open(shown));
    assert!(held.new_note.composing);
    assert_eq!(held.new_note.body, "还在");
    let (closed, released) = form::press_margin_toggle(shown, &held);
    assert!(!form::margin_column_open(closed));
    assert!(!released.new_note.composing);
    assert_eq!(released.new_note.body, "还在");
    let reopened = spike_library::margin::retarget(&released, &passage.book, "", passage.page);
    assert!(!reopened.new_note.composing);
    assert_eq!(reopened.new_note.body, "还在");
    let saved = form::commit_ink(&reopened, "还在", &visible);
    assert!(saved.new_note.body.is_empty());
    let notes = spike_library::margin::Notes::open(&dir.join("annotations.sqlite")).unwrap();
    let stored = notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert!(stored.iter().any(|note| note.body == "还在"));
    let key = spike_library::margin::CardKey {
        book: passage.book.clone(),
        note_id: id,
        kind: spike_library::margin::CardKind::Edit,
    };
    let editing = spike_library::margin::compose_card(
        &spike_library::margin::type_card(
            &spike_library::margin::begin_card(&saved, key.clone(), "旧批注"),
            &key,
            "改过",
        ),
        &key,
        true,
    );
    let kept = form::commit_card(&editing, &key, "改过");
    assert!(matches!(kept.face, spike_library::margin::Face::Card(_)));
    assert!(kept.draft(&key).unwrap().composing);
    assert_eq!(kept.draft(&key).unwrap().body, "改过");
    let same = spike_library::margin::retarget(&kept, &passage.book, "", passage.page);
    assert!(same.draft(&key).unwrap().composing);
    assert!(notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap()
        .iter()
        .any(|note| note.id == id && note.body == "旧批注"));
    let runtime = nsh_core::element::reactive::Runtime::default();
    let _entered = runtime.enter();
    let (owner, continued) = nsh_core::element::reactive::create_root(|| {
        let note = signal(same);
        let visit = signal(visit::open_cover(
            &visit::Visit::shelf(),
            &passage.book,
            passage.page,
        ));
        let shell_form = signal(closed);
        let sent = Sent(std::cell::RefCell::new(Vec::new()));
        assert_eq!(
            apply_leave(&visit, &shell_form, &note, visit::LeaveKey::Escape, &sent),
            None
        );
        assert_eq!(visit.get().surface, Surface::Library);
        assert!(!note.get().draft(&key).unwrap().composing);
        assert_eq!(note.get().draft(&key).unwrap().body, "改过");
        spike_library::margin::retarget(&note.get(), &passage.book, "", passage.page)
    });
    owner.dispose();
    assert!(!continued.draft(&key).unwrap().composing);
    assert_eq!(continued.draft(&key).unwrap().body, "改过");
    let written = form::commit_card(&continued, &key, "改过");
    assert!(matches!(written.face, spike_library::margin::Face::New));
    drop(notes);
    let stored = spike_library::margin::Notes::open(&dir.join("annotations.sqlite"))
        .unwrap()
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert!(stored
        .iter()
        .any(|note| note.id == id && note.body == "改过"));
    assert!(stored.iter().any(|note| note.body == "还在"));
    drop(restore);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn open_dialog_suppressed_under_agent_action_guard() {
    assert!(super::should_open_native_dialog());

    let runtime = nsh_core::element::reactive::Runtime::default();
    let _entered = runtime.enter();
    let (owner, ()) = nsh_core::element::reactive::create_root(|| {
        let arrival = signal((0_u64, String::new()));
        let catalog = signal(super::empty_catalog());
        let nested_owner = nsh_core::element::reactive::Owner::current();
        let imports = super::Imports::install(nested_owner, catalog);

        nsh_ui_sdk::with_agent_action_guard(|| {
            assert!(!super::should_open_native_dialog());
            super::choose_book(arrival);
            super::apply_chosen(nested_owner, &catalog, &imports);
        });

        assert_eq!(arrival.get(), (0, String::new()));
    });
    owner.dispose();

    assert!(super::should_open_native_dialog());
}
