use super::*;

/// The characters a search offset counts. The same order the page uses:
/// normalize, strip untrusted scripts, then the word-start decoration, then the
/// em-dash joiner.
pub(super) fn search_chapter(raw: &str) -> String {
    let html = spike_epub::normalize_chapter(raw);
    let html = spike_epub::strip_untrusted_scripts(&html);
    let bold = crate::settings::bold_word_starts(&crate::settings::path());
    let html = crate::bold_word::decorate(&html, bold);
    spike_epub::dom_text(&html)
}

impl State {
    pub(super) fn begin_find(&mut self, book: &str, query: &str, generation: u64) {
        self.stop_find();
        let query = query.trim();
        if book.is_empty() || query.is_empty() || book != self.book_path {
            return;
        }
        self.find = Some(FindJob {
            book: book.to_string(),
            query: query.to_string(),
            generation,
            next: 0,
            total: 0,
            ready: self.web.is_none(),
            spine: Vec::new(),
            hits: Vec::new(),
            text_units: 0,
            empty_units: 0,
            failed_units: 0,
        });
    }

    pub(super) fn stop_find(&mut self) {
        self.find = None;
        self.find_paint.clear();
        self.find_current = None;
        if let Some(web) = &self.web {
            web.clear_find();
        }
        if let Some(session) = self.typeset.as_mut() {
            session.set_find(Vec::new());
        }
        crate::web::set_find_boot("[]");
    }

    pub(super) fn pump_find(&mut self) -> bool {
        if self.find.is_none() {
            return false;
        }
        let book = self
            .find
            .as_ref()
            .map(|job| job.book.clone())
            .unwrap_or_default();
        if book != self.book_path {
            self.stop_find();
            return true;
        }
        let done = self
            .find
            .as_ref()
            .is_some_and(|job| job.total > 0 && job.next >= job.total);
        if done {
            return false;
        }
        if self.mode == Mode::Typeset {
            self.pump_typeset_find()
        } else if self.web.is_some() {
            self.pump_epub_find()
        } else if self.pdf.is_some() {
            self.pump_pdf_find()
        } else {
            self.fail_find()
        }
    }

    pub(super) fn fail_find(&mut self) -> bool {
        if let Some(job) = self.find.as_mut() {
            job.total = 1;
            job.next = 1;
            job.failed_units = 1;
            job.ready = true;
        }
        true
    }

    pub(super) fn pump_pdf_find(&mut self) -> bool {
        let index = self.find.as_ref().map(|job| job.next).unwrap_or(0);
        let total = self
            .pdf
            .as_ref()
            .map(|pdf| pdf.doc.page_count())
            .unwrap_or(0);
        if total == 0 {
            return self.fail_find();
        }
        if let Some(job) = self.find.as_mut() {
            job.total = total;
        }
        if index >= total {
            return false;
        }
        let query = self
            .find
            .as_ref()
            .map(|job| job.query.clone())
            .unwrap_or_default();
        let read = {
            let Some(pdf) = self.pdf.as_ref() else {
                return self.fail_find();
            };
            pdf.doc.search_page(index)
        };
        match read {
            PageRead::Text(text) => {
                let hits = spike_library::column::hits_in(
                    &text.plain,
                    &query,
                    index as u32 + 1,
                    "",
                    spike_library::column::IndexKind::Chars,
                );
                for hit in &hits {
                    for glyph in text
                        .glyphs
                        .iter()
                        .filter(|glyph| glyph.index >= hit.start && glyph.index < hit.end)
                    {
                        self.find_paint.push(FindPaint {
                            page: index,
                            start: hit.start,
                            end: hit.end,
                            quad: glyph.quad,
                        });
                    }
                }
                if let Some(job) = self.find.as_mut() {
                    job.text_units = job.text_units.saturating_add(1);
                    job.hits.extend(hits);
                    job.next += 1;
                }
                if let Some(pdf) = self.pdf.as_mut() {
                    pdf.text.insert(index, text);
                }
            }
            PageRead::Empty => {
                if let Some(job) = self.find.as_mut() {
                    job.empty_units = job.empty_units.saturating_add(1);
                    job.next += 1;
                }
            }
            PageRead::Failed(_) => {
                if let Some(job) = self.find.as_mut() {
                    job.failed_units = job.failed_units.saturating_add(1);
                    job.next += 1;
                }
            }
        }
        true
    }

    pub(super) fn pump_epub_find(&mut self) -> bool {
        let ready = self.find.as_ref().is_some_and(|job| job.ready);
        if !ready {
            let path = self.book_path.clone();
            match spike_epub::pack(&path) {
                Ok(packed) => {
                    let spine = packed
                        .spine
                        .iter()
                        .filter_map(|href| {
                            let bytes = packed.files.get(href)?;
                            let raw = String::from_utf8_lossy(bytes);
                            let text = search_chapter(&raw);
                            Some((href.clone(), text))
                        })
                        .collect::<Vec<_>>();
                    if let Some(job) = self.find.as_mut() {
                        job.total = spine.len();
                        job.ready = true;
                        job.spine = spine;
                        if job.total == 0 {
                            job.empty_units = 1;
                            job.total = 1;
                            job.next = 1;
                        }
                    }
                }
                Err(_) => return self.fail_find(),
            }
        }
        let index = self.find.as_ref().map(|job| job.next).unwrap_or(0);
        let total = self.find.as_ref().map(|job| job.total).unwrap_or(0);
        if index >= total {
            return true;
        }
        let unit = self
            .find
            .as_ref()
            .and_then(|job| job.spine.get(index).cloned());
        let Some((href, text)) = unit else {
            return true;
        };
        let query = self
            .find
            .as_ref()
            .map(|job| job.query.clone())
            .unwrap_or_default();
        let web_href = self
            .web
            .as_ref()
            .and_then(|web| {
                web.spine().into_iter().find(|item| {
                    spike_epub::normalize_href(item) == spike_epub::normalize_href(&href)
                })
            })
            .unwrap_or(href);
        let unit = self
            .web
            .as_ref()
            .and_then(|web| {
                web.spine().iter().position(|item| {
                    spike_epub::normalize_href(item) == spike_epub::normalize_href(&web_href)
                })
            })
            .map(|at| at as u32 + 1)
            .unwrap_or(index as u32 + 1);
        let hits = if text.trim().is_empty() {
            Vec::new()
        } else {
            spike_library::column::hits_in(
                &text,
                &query,
                unit,
                &web_href,
                spike_library::column::IndexKind::Utf16,
            )
        };
        if let Some(job) = self.find.as_mut() {
            if text.trim().is_empty() {
                job.empty_units = job.empty_units.saturating_add(1);
            } else {
                job.text_units = job.text_units.saturating_add(1);
                job.hits.extend(hits);
            }
            job.next += 1;
        }
        self.paint_epub_hits();
        true
    }

    pub(super) fn paint_epub_hits(&self) {
        let Some(web) = &self.web else {
            return;
        };
        let shown = spike_epub::normalize_href(&web.href());
        let current = self.find_current;
        let hits = self
            .find
            .as_ref()
            .map(|job| {
                job.hits
                    .iter()
                    .filter(|hit| spike_epub::normalize_href(&hit.href) == shown)
                    .map(|hit| {
                        json!({
                            "start": hit.start,
                            "end": hit.end,
                            "current": current == Some((hit.page, hit.start, hit.end)),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        web.paint_find(&Value::Array(hits).to_string());
    }

    pub(super) fn pump_typeset_find(&mut self) -> bool {
        let loaded = self
            .find
            .as_ref()
            .is_some_and(|job| job.ready && !job.spine.is_empty());
        if !loaded {
            let path = self.book_path.clone();
            match spike_epub::pack(&path) {
                Ok(packed) => {
                    let spine = packed
                        .spine
                        .iter()
                        .filter_map(|href| {
                            let bytes = packed.files.get(href)?;
                            let raw = String::from_utf8_lossy(bytes);
                            Some((href.clone(), raw.into_owned()))
                        })
                        .collect::<Vec<_>>();
                    if let Some(job) = self.find.as_mut() {
                        job.total = spine.len();
                        job.ready = true;
                        job.spine = spine;
                        if job.total == 0 {
                            job.empty_units = 1;
                            job.total = 1;
                            job.next = 1;
                        }
                    }
                }
                Err(_) => return self.fail_find(),
            }
        }
        let index = self.find.as_ref().map(|job| job.next).unwrap_or(0);
        let total = self.find.as_ref().map(|job| job.total).unwrap_or(0);
        if index >= total {
            return true;
        }
        let unit = self
            .find
            .as_ref()
            .and_then(|job| job.spine.get(index).cloned());
        let Some((href, text)) = unit else {
            return true;
        };
        let query = self
            .find
            .as_ref()
            .map(|job| job.query.clone())
            .unwrap_or_default();
        let chapter = slowpage_typeset::chapter_text(&text);
        let plain = chapter.plain().to_string();
        let mut hits = if plain.trim().is_empty() {
            Vec::new()
        } else {
            spike_library::column::hits_in(
                &plain,
                &query,
                index as u32 + 1,
                &href,
                spike_library::column::IndexKind::Chars,
            )
        };
        for hit in &mut hits {
            hit.start = chapter.to_web(hit.start);
            hit.end = chapter.to_web(hit.end);
            hit.kind = spike_library::column::IndexKind::Utf16;
        }
        if let Some(job) = self.find.as_mut() {
            if plain.trim().is_empty() {
                job.empty_units = job.empty_units.saturating_add(1);
            } else {
                job.text_units = job.text_units.saturating_add(1);
                job.hits.extend(hits);
            }
            job.next += 1;
        }
        self.paint_typeset_hits();
        true
    }

    pub(super) fn paint_typeset_hits(&mut self) {
        let shown = self
            .typeset
            .as_ref()
            .map(|session| spike_epub::normalize_href(session.href()))
            .unwrap_or_default();
        let current = self.find_current;
        let hits = self
            .find
            .as_ref()
            .map(|job| {
                job.hits
                    .iter()
                    .filter(|hit| spike_epub::normalize_href(&hit.href) == shown)
                    .map(|hit| {
                        (
                            hit.start,
                            hit.end,
                            current == Some((hit.page, hit.start, hit.end)),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(session) = self.typeset.as_mut() {
            let spans = hits
                .into_iter()
                .map(|(start, end, current)| crate::typeset_page::FindSpan {
                    start: session.local_offset(start),
                    end: session.local_offset(end),
                    current,
                })
                .collect();
            session.set_find(spans);
        }
    }

    pub(super) fn find_snapshot(&self) -> Value {
        let Some(job) = &self.find else {
            return Value::Null;
        };
        json!({
            "book": job.book,
            "query": job.query,
            "generation": job.generation,
            "seen": job.next,
            "total": job.total,
            "text_units": job.text_units,
            "empty_units": job.empty_units,
            "failed_units": job.failed_units,
            "done": job.total > 0 && job.next >= job.total,
            "nav": spike_library::column::nav_epoch(),
            "hits": job.hits.iter().map(|hit| json!({
                "page": hit.page,
                "href": hit.href,
                "start": hit.start,
                "end": hit.end,
                "kind": match hit.kind {
                    spike_library::column::IndexKind::Chars => "chars",
                    spike_library::column::IndexKind::Utf16 => "utf16",
                },
                "snippet": hit.snippet,
            })).collect::<Vec<_>>(),
        })
    }

    pub(super) fn page_decoration(&self) -> PageDecoration {
        let notes = match &self.anchor {
            Some(Anchor::Pdf { quads, .. }) => quads.clone(),
            _ => Vec::new(),
        };
        PageDecoration {
            anchor_page: self.anchor_page,
            notes,
            stored: self.pdf_marks.stored(),
            paint: self.find_paint.clone(),
            current: self.find_current,
            scale: self.scale,
        }
    }
}

pub(super) fn decorate_page(shown: &mut Rgba, index: usize, decoration: &PageDecoration) {
    let live = if decoration.anchor_page == Some(index as u32) {
        decoration.notes.clone()
    } else {
        Vec::new()
    };
    let stored = decoration
        .stored
        .iter()
        .find(|(page, _)| *page == index as u32)
        .map(|(_, quads)| quads.as_slice())
        .unwrap_or(&[]);
    let notes = spike_pdf::highlight_quads(&live, stored);
    let marks = decoration
        .paint
        .iter()
        .filter(|paint| paint.page == index)
        .map(|paint| {
            let underline = notes.iter().any(|note| boxes_overlap(&paint.quad, note));
            let current = decoration.current.is_some_and(|(page, start, end)| {
                page == index as u32 + 1 && paint.start == start && paint.end == end
            });
            FindMark {
                quad: paint.quad,
                current,
                underline,
            }
        })
        .collect::<Vec<_>>();
    let (fills, lines): (Vec<_>, Vec<_>) = marks.into_iter().partition(|mark| !mark.underline);
    if !fills.is_empty() {
        paint_find(shown, &fills, decoration.scale);
    }
    if !notes.is_empty() {
        paint_highlight(shown, &notes, decoration.scale);
    }
    if !lines.is_empty() {
        paint_find(shown, &lines, decoration.scale);
    }
}

fn boxes_overlap(a: &spike_report::Quad, b: &spike_report::Quad) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

pub(super) fn excerpt_window(text: &str, offset: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        return String::new();
    }
    let at = (offset as usize).min(units.len() - 1);
    let from = at.saturating_sub(12);
    let to = (at + 36).min(units.len());
    String::from_utf16_lossy(&units[from..to])
}

#[cfg(test)]
mod tests {
    use super::search_chapter;

    #[test]
    fn search_chapter_strips_body_scripts_before_computing_utf16_offsets() {
        let plain = search_chapter("<body><script>abcd</script><p>Target</p></body>");
        assert_eq!(plain, "Target");
        let hits = spike_library::column::hits_in(
            &plain,
            "Target",
            1,
            "ch1.xhtml",
            spike_library::column::IndexKind::Utf16,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].start, hits[0].end), (0, 6));
    }
}
