use super::*;

fn det(kind: BlockKind, rect: [f32; 4], text: &str) -> RawDetection {
    RawDetection {
        kind,
        norm_rect: rect,
        score: 0.95,
        text: text.to_string(),
    }
}

#[test]
fn two_column_reading_order_respects_spanning_title_and_columns() {
    let detections = vec![
        det(
            BlockKind::Text,
            [0.54, 0.25, 0.92, 0.40],
            "Right col para 1",
        ),
        det(BlockKind::Text, [0.08, 0.45, 0.46, 0.60], "Left col para 2"),
        det(
            BlockKind::DocTitle,
            [0.12, 0.08, 0.88, 0.16],
            "Attention Is All You Need",
        ),
        det(
            BlockKind::Text,
            [0.54, 0.45, 0.92, 0.60],
            "Right col para 2",
        ),
        det(BlockKind::Text, [0.08, 0.25, 0.46, 0.40], "Left col para 1"),
        det(
            BlockKind::Table,
            [0.10, 0.66, 0.90, 0.82],
            "Full width results table",
        ),
        det(
            BlockKind::Text,
            [0.54, 0.84, 0.92, 0.90],
            "Right footer band para",
        ),
        det(
            BlockKind::Text,
            [0.08, 0.84, 0.46, 0.90],
            "Left footer band para",
        ),
    ];

    let layout = post_process_page(1, detections);
    let texts: Vec<&str> = layout.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Attention Is All You Need",
            "Left col para 1",
            "Left col para 2",
            "Right col para 1",
            "Right col para 2",
            "Full width results table",
            "Left footer band para",
            "Right footer band para",
        ]
    );
    assert_eq!(layout.blocks[0].block_id, "p1-b0");
    assert_eq!(layout.blocks[7].reading_order, 7);
}

#[test]
fn header_footer_and_page_number_blocks_are_stripped() {
    let detections = vec![
        det(
            BlockKind::Header,
            [0.10, 0.02, 0.90, 0.05],
            "Journal of Machine Learning",
        ),
        det(BlockKind::Text, [0.46, 0.02, 0.54, 0.05], "Page 14 / 32"),
        det(
            BlockKind::Text,
            [0.10, 0.15, 0.90, 0.40],
            "Core body paragraph.",
        ),
        det(
            BlockKind::Footer,
            [0.10, 0.95, 0.90, 0.98],
            "Copyright 2026",
        ),
        det(BlockKind::PageNumber, [0.48, 0.95, 0.52, 0.98], "14"),
    ];

    let layout = post_process_page(14, detections);
    assert_eq!(layout.blocks.len(), 1);
    assert_eq!(layout.blocks[0].text, "Core body paragraph.");
}

#[test]
fn formula_number_merges_right_side_and_below_within_one_and_half_line_heights() {
    let detections = vec![
        det(
            BlockKind::Text,
            [0.10, 0.10, 0.90, 0.125],
            "Consider the identity:",
        ),
        det(BlockKind::Formula, [0.22, 0.20, 0.72, 0.26], "E = mc^2"),
        det(BlockKind::Text, [0.82, 0.215, 0.88, 0.245], "(1)"),
        det(
            BlockKind::Formula,
            [0.22, 0.35, 0.72, 0.41],
            "a^2 + b^2 = c^2",
        ),
        det(BlockKind::FormulaNumber, [0.80, 0.425, 0.88, 0.45], "(2.3)"),
        det(BlockKind::Text, [0.10, 0.46, 0.90, 0.485], "(3)"),
    ];

    let layout = post_process_page(2, detections);
    let formulas: Vec<&LayoutBlock> = layout
        .blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Formula)
        .collect();
    assert_eq!(formulas.len(), 2);
    assert_eq!(formulas[0].text, "E = mc^2 (1)");
    assert_eq!(formulas[0].norm_rect, [0.22, 0.20, 0.88, 0.26]);
    assert_eq!(formulas[1].text, "a^2 + b^2 = c^2 (2.3)");
    assert_eq!(formulas[1].norm_rect, [0.22, 0.35, 0.88, 0.45]);
    assert!(layout.blocks.iter().any(|b| b.text == "(3)"));
}

#[test]
fn two_column_formula_merge_does_not_absorb_right_column_text() {
    let detections = vec![
        det(BlockKind::Text, [0.08, 0.12, 0.46, 0.15], "Left intro line"),
        det(
            BlockKind::Formula,
            [0.12, 0.22, 0.38, 0.28],
            "x_t = f(x_{t-1})",
        ),
        det(BlockKind::Text, [0.08, 0.34, 0.46, 0.37], "Left follow-up"),
        det(
            BlockKind::Text,
            [0.54, 0.12, 0.92, 0.15],
            "Right intro line",
        ),
        det(BlockKind::Text, [0.54, 0.23, 0.60, 0.26], "(1)"),
        det(BlockKind::Text, [0.54, 0.34, 0.92, 0.37], "Right follow-up"),
    ];

    let layout = post_process_page(3, detections);
    let formula = layout.blocks.iter().find(|b| b.kind == BlockKind::Formula);
    assert!(formula.is_some());
    if let Some(formula) = formula {
        assert_eq!(formula.text, "x_t = f(x_{t-1})");
        assert!(formula.norm_rect[2] < 0.50);
    }
    assert!(layout.blocks.iter().any(|b| b.text == "(1)"));
}

struct FlakyBackend;
impl LayoutBackend for FlakyBackend {
    fn name(&self) -> &'static str {
        "flaky-test-backend"
    }

    fn detect_page(
        &self,
        page: u32,
        _image: &PageImageRef<'_>,
    ) -> Result<Vec<RawDetection>, String> {
        match page {
            1 => Ok(vec![det(
                BlockKind::Text,
                [0.10, 0.10, 0.90, 0.30],
                "Clean page one",
            )]),
            2 => Err("corrupted tensor on page 2".into()),
            3 => panic!("unexpected panic on page 3"),
            _ => Ok(Vec::new()),
        }
    }
}

#[test]
fn single_page_fault_isolation_degrades_only_failed_pages() {
    let img = PageImageRef {
        width: 4,
        height: 4,
        rgba: &[255u8; 64],
    };
    let pages = [
        PageInput {
            page: 1,
            image: img,
            raw_text: "raw p1",
        },
        PageInput {
            page: 2,
            image: img,
            raw_text: "Fallback raw text for page 2",
        },
        PageInput {
            page: 3,
            image: img,
            raw_text: "Fallback raw text for page 3",
        },
    ];

    let results = analyze_document(&pages, &FlakyBackend, max_concurrent_documents(16 << 30));
    assert_eq!(results.len(), 3);

    assert!(results[0].fallback_reason.is_none());
    assert_eq!(results[0].blocks[0].kind, BlockKind::Text);
    assert_eq!(results[0].blocks[0].text, "Clean page one");

    assert!(results[1]
        .fallback_reason
        .as_deref()
        .is_some_and(|r| r.contains("corrupted tensor")));
    assert_eq!(results[1].blocks[0].kind, BlockKind::FallbackRaw);
    assert_eq!(results[1].blocks[0].text, "Fallback raw text for page 2");

    assert!(results[2]
        .fallback_reason
        .as_deref()
        .is_some_and(|r| r.contains("panicked")));
    assert_eq!(results[2].blocks[0].kind, BlockKind::FallbackRaw);
    assert_eq!(results[2].blocks[0].text, "Fallback raw text for page 3");
}

#[test]
fn concurrency_cap_scales_down_below_12_gib() {
    assert_eq!(max_concurrent_documents(8 * 1024 * 1024 * 1024), 1);
    assert_eq!(max_concurrent_documents(LOW_MEMORY_THRESHOLD_BYTES - 1), 1);
    assert_eq!(max_concurrent_documents(LOW_MEMORY_THRESHOLD_BYTES), 2);
    assert_eq!(max_concurrent_documents(64 * 1024 * 1024 * 1024), 2);
}

#[test]
fn manifest_sha256_verification_and_path_resolution() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let dir = std::env::temp_dir().join(format!("slowpage-layout-manifest-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let default_path = PP_DOCLAYOUT_V3_FP16.resolve_path(&dir, None);
    assert!(default_path.ends_with("models/pp_doclayout_v3_fp16.onnx"));

    let custom = dir.join("custom-model.onnx");
    let resolved_override = PP_DOCLAYOUT_V3_FP16.resolve_path(&dir, Some(&custom));
    assert_eq!(resolved_override, custom);

    // Missing file fails cleanly.
    assert!(matches!(
        PP_DOCLAYOUT_V3_FP16.verify_file(&custom),
        Err(LayoutError::MissingModel { .. })
    ));

    // Empty 0-byte/truncated file is always rejected.
    let _ = std::fs::write(&custom, b"");
    assert!(matches!(
        PP_DOCLAYOUT_V3_FP16.verify_file(&custom),
        Err(LayoutError::EmptyModelFile { .. })
    ));

    // Pinned release manifest rejects non-matching non-empty files.
    let _ = std::fs::write(&custom, b"non-empty-bytes");
    assert!(matches!(
        PP_DOCLAYOUT_V3_FP16.verify_file(&custom),
        Err(LayoutError::DigestMismatch { .. })
    ));

    // Pinned manifest verifies non-empty fixture weights and rejects tampering or empty files.
    let fixture_manifest = ModelManifest {
        id: "test-pinned-model",
        filename: "fixture.onnx",
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        approx_bytes: 3,
    };
    let _ = std::fs::write(&custom, b"");
    assert!(matches!(
        fixture_manifest.verify_file(&custom),
        Err(LayoutError::EmptyModelFile { .. })
    ));
    let _ = std::fs::write(&custom, b"tampered-bytes");
    assert!(matches!(
        fixture_manifest.verify_file(&custom),
        Err(LayoutError::DigestMismatch { .. })
    ));
    let _ = std::fs::write(&custom, b"abc");
    assert!(fixture_manifest.verify_file(&custom).is_ok());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn page_layout_json_round_trip_preserves_blocks_and_unicode() {
    let original = PageLayout {
        page: 7,
        fallback_reason: None,
        blocks: vec![
            LayoutBlock {
                block_id: "p7-b0".into(),
                kind: BlockKind::DocTitle,
                reading_order: 0,
                norm_rect: [0.1, 0.08, 0.9, 0.14],
                text: "第 7 章：\"引语\"与公式\n换行".into(),
            },
            LayoutBlock {
                block_id: "p7-b1".into(),
                kind: BlockKind::Formula,
                reading_order: 1,
                norm_rect: [0.2, 0.3, 0.85, 0.36],
                text: "f(x) = \\sum x_i (1)".into(),
            },
        ],
    };

    let json = original.to_json();
    let decoded = PageLayout::from_json(&json);
    assert_eq!(decoded, Ok(original));
}
