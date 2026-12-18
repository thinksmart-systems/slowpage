//! Unified navigation tree merging native outlines, layout-detected titles, and personal
//! bookmarks, with non-destructive SQLite rename/reparent overrides.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Origin of a navigation entry before merging into the unified tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum NavSource {
    Outline,
    LayoutTitle,
    Bookmark,
}

impl NavSource {
    const fn rank(self) -> u8 {
        match self {
            Self::Outline => 0,
            Self::LayoutTitle => 1,
            Self::Bookmark => 2,
        }
    }
}

/// Stable identifier that survives PDF/EPUB re-parses without mutating source files.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StableNavKey {
    pub page: u32,
    pub normalized_title_hash: u64,
    pub occurrence: u32,
}

impl StableNavKey {
    pub fn from_title(page: u32, title: &str, occurrence: u32) -> Self {
        Self {
            page,
            normalized_title_hash: normalized_title_hash(title),
            occurrence,
        }
    }

    pub fn hash_hex(&self) -> String {
        format!("{:016x}", self.normalized_title_hash)
    }

    fn from_hex(page: u32, hex: &str, occurrence: u32) -> Option<Self> {
        let hash = u64::from_str_radix(hex, 16).ok()?;
        Some(Self {
            page,
            normalized_title_hash: hash,
            occurrence,
        })
    }
}

/// Normalizes a heading or bookmark title for stable matching across re-parses.
pub fn normalize_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() || matches!(ch, '\u{00a0}' | '\u{200b}' | '\u{feff}') {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Deterministic 64-bit FNV-1a hash of [`normalize_title`].
pub fn normalized_title_hash(raw: &str) -> u64 {
    let norm = normalize_title(raw);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in norm.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Raw navigation item fed into [`build_navigation_tree`].
#[derive(Clone, Debug, PartialEq)]
pub struct NavEntryInput {
    pub source: NavSource,
    pub title: String,
    pub page: u32,
    pub reading_order: u32,
    pub level: u8,
    pub y_norm: f32,
}

impl NavEntryInput {
    pub fn outline(title: impl Into<String>, page: u32, reading_order: u32, level: u8) -> Self {
        Self {
            source: NavSource::Outline,
            title: title.into(),
            page,
            reading_order,
            level: level.max(1),
            y_norm: 0.0,
        }
    }

    pub fn layout_title(
        title: impl Into<String>,
        page: u32,
        reading_order: u32,
        level: u8,
        y_norm: f32,
    ) -> Self {
        Self {
            source: NavSource::LayoutTitle,
            title: title.into(),
            page,
            reading_order,
            level: level.max(1),
            y_norm,
        }
    }

    pub fn bookmark(title: impl Into<String>, page: u32, reading_order: u32, y_norm: f32) -> Self {
        Self {
            source: NavSource::Bookmark,
            title: title.into(),
            page,
            reading_order,
            level: 1,
            y_norm,
        }
    }
}

/// Non-destructive user override stored in SQLite for a single navigation entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavOverride {
    pub key: StableNavKey,
    pub custom_title: Option<String>,
    pub parent_key: Option<StableNavKey>,
    pub force_root: bool,
    pub level_override: Option<u8>,
}

/// One node in the merged, preorder-sorted navigation tree.
#[derive(Clone, Debug, PartialEq)]
pub struct NavNode {
    pub key: StableNavKey,
    pub source: NavSource,
    pub title: String,
    pub original_title: String,
    pub page: u32,
    pub reading_order: u32,
    pub level: u8,
    pub children: Vec<NavNode>,
}

/// Strictly preorder-sorted unified navigation tree for one book.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NavigationTree {
    pub roots: Vec<NavNode>,
}

impl NavigationTree {
    /// Returns all nodes in depth-first preorder traversal.
    pub fn flatten_preorder(&self) -> Vec<&NavNode> {
        let mut out = Vec::new();
        for root in &self.roots {
            collect_preorder(root, &mut out);
        }
        out
    }

    /// Finds a node anywhere in the tree by its [`StableNavKey`].
    pub fn find_by_key(&self, key: &StableNavKey) -> Option<&NavNode> {
        self.flatten_preorder()
            .into_iter()
            .find(|node| &node.key == key)
    }

    /// Verifies that every sibling list is sorted in non-decreasing document order
    /// `(page, reading_order, source_rank, occurrence)` and every key is unique.
    pub fn is_strictly_preorder_sorted(&self) -> bool {
        let mut seen = HashSet::new();
        check_sibling_order(&self.roots, &mut seen)
    }
}

fn collect_preorder<'a>(node: &'a NavNode, out: &mut Vec<&'a NavNode>) {
    out.push(node);
    for child in &node.children {
        collect_preorder(child, out);
    }
}

fn node_order_key(node: &NavNode) -> (u32, u32, u8, u32) {
    (
        node.page,
        node.reading_order,
        node.source.rank(),
        node.key.occurrence,
    )
}

fn check_sibling_order(nodes: &[NavNode], seen: &mut HashSet<StableNavKey>) -> bool {
    let mut prev: Option<(u32, u32, u8, u32)> = None;
    for node in nodes {
        if !seen.insert(node.key.clone()) {
            return false;
        }
        let current = node_order_key(node);
        if let Some(prev_key) = prev {
            if current < prev_key {
                return false;
            }
        }
        prev = Some(current);
        if !check_sibling_order(&node.children, seen) {
            return false;
        }
    }
    true
}

#[derive(Clone)]
struct StagedEntry {
    key: StableNavKey,
    source: NavSource,
    title: String,
    original_title: String,
    page: u32,
    reading_order: u32,
    level: u8,
    y_quant: i32,
    input_idx: usize,
}

/// Merges native outlines, layout-detected titles, and personal bookmarks into one strictly
/// preorder-sorted tree, applying any persisted rename/reparent overrides.
pub fn build_navigation_tree(
    outline: &[NavEntryInput],
    layout_titles: &[NavEntryInput],
    bookmarks: &[NavEntryInput],
    overrides: &[NavOverride],
) -> NavigationTree {
    // Track outline (page, hash) pairs so duplicate layout titles do not clutter the tree.
    let outline_signatures: HashSet<(u32, u64)> = outline
        .iter()
        .filter(|e| !e.title.trim().is_empty())
        .map(|e| (e.page, normalized_title_hash(&e.title)))
        .collect();

    let mut combined: Vec<(usize, NavEntryInput)> = Vec::new();
    let mut seq = 0usize;

    for entry in outline {
        if !entry.title.trim().is_empty() {
            combined.push((seq, entry.clone()));
            seq += 1;
        }
    }
    for entry in layout_titles {
        let trimmed = entry.title.trim();
        if trimmed.is_empty() {
            continue;
        }
        let sig = (entry.page, normalized_title_hash(trimmed));
        if outline_signatures.contains(&sig) {
            continue;
        }
        combined.push((seq, entry.clone()));
        seq += 1;
    }
    for entry in bookmarks {
        if !entry.title.trim().is_empty() {
            combined.push((seq, entry.clone()));
            seq += 1;
        }
    }

    if combined.is_empty() {
        return NavigationTree::default();
    }

    combined.sort_by(|(idx_a, a), (idx_b, b)| {
        let y_a = (a.y_norm.clamp(0.0, 1.0) * 10_000.0).round() as i32;
        let y_b = (b.y_norm.clamp(0.0, 1.0) * 10_000.0).round() as i32;
        a.page
            .cmp(&b.page)
            .then_with(|| a.reading_order.cmp(&b.reading_order))
            .then_with(|| y_a.cmp(&y_b))
            .then_with(|| a.source.rank().cmp(&b.source.rank()))
            .then_with(|| idx_a.cmp(idx_b))
    });

    let override_map: HashMap<&StableNavKey, &NavOverride> =
        overrides.iter().map(|ov| (&ov.key, ov)).collect();

    let mut occurrence_counts: HashMap<(u32, u64), u32> = HashMap::new();
    let mut staged: Vec<StagedEntry> = Vec::with_capacity(combined.len());

    for (input_idx, entry) in combined {
        let original_title = entry.title.trim().to_string();
        let hash = normalized_title_hash(&original_title);
        let occ_slot = occurrence_counts.entry((entry.page, hash)).or_insert(0);
        let occurrence = *occ_slot;
        *occ_slot += 1;

        let key = StableNavKey {
            page: entry.page,
            normalized_title_hash: hash,
            occurrence,
        };
        let ov = override_map.get(&key).copied();
        let title = ov
            .and_then(|o| o.custom_title.as_deref())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| original_title.clone());
        let level = ov
            .and_then(|o| o.level_override)
            .unwrap_or(entry.level)
            .max(1);

        staged.push(StagedEntry {
            key,
            source: entry.source,
            title,
            original_title,
            page: entry.page,
            reading_order: entry.reading_order,
            level,
            y_quant: (entry.y_norm.clamp(0.0, 1.0) * 10_000.0).round() as i32,
            input_idx,
        });
    }

    let key_to_idx: HashMap<StableNavKey, usize> = staged
        .iter()
        .enumerate()
        .map(|(idx, item)| (item.key.clone(), idx))
        .collect();

    // Determine natural parent for every staged node.
    let mut parent_of: Vec<Option<usize>> = vec![None; staged.len()];
    let mut heading_stack: Vec<usize> = Vec::new();
    let mut last_heading: Option<usize> = None;

    for idx in 0..staged.len() {
        let item = &staged[idx];
        if item.source == NavSource::Bookmark {
            parent_of[idx] = last_heading;
        } else {
            while let Some(&top) = heading_stack.last() {
                if staged[top].level >= item.level {
                    heading_stack.pop();
                } else {
                    break;
                }
            }
            parent_of[idx] = heading_stack.last().copied();
            heading_stack.push(idx);
            last_heading = Some(idx);
        }
    }

    // Apply non-destructive reparent overrides with cycle protection.
    for (idx, item) in staged.iter().enumerate() {
        let Some(ov) = override_map.get(&item.key).copied() else {
            continue;
        };
        if ov.force_root {
            parent_of[idx] = None;
            continue;
        }
        if let Some(ref target_key) = ov.parent_key {
            if let Some(&target_idx) = key_to_idx.get(target_key) {
                if !would_create_cycle(idx, target_idx, &parent_of) {
                    parent_of[idx] = Some(target_idx);
                }
            }
        }
    }

    // Assemble children lists and sort every sibling list strictly in document order.
    let mut children_map: Vec<Vec<usize>> = vec![Vec::new(); staged.len()];
    let mut root_indices: Vec<usize> = Vec::new();

    for (idx, parent) in parent_of.iter().enumerate() {
        match *parent {
            Some(p) => children_map[p].push(idx),
            None => root_indices.push(idx),
        }
    }

    let sort_indices = |list: &mut Vec<usize>| {
        list.sort_by(|&a, &b| {
            let ea = &staged[a];
            let eb = &staged[b];
            ea.page
                .cmp(&eb.page)
                .then_with(|| ea.reading_order.cmp(&eb.reading_order))
                .then_with(|| ea.y_quant.cmp(&eb.y_quant))
                .then_with(|| ea.source.rank().cmp(&eb.source.rank()))
                .then_with(|| ea.key.occurrence.cmp(&eb.key.occurrence))
                .then_with(|| ea.input_idx.cmp(&eb.input_idx))
        });
    };

    sort_indices(&mut root_indices);
    for list in &mut children_map {
        sort_indices(list);
    }

    let roots = root_indices
        .into_iter()
        .map(|idx| materialize_node(idx, &staged, &children_map))
        .collect();

    NavigationTree { roots }
}

fn would_create_cycle(node: usize, candidate_parent: usize, parent_of: &[Option<usize>]) -> bool {
    let mut cursor = Some(candidate_parent);
    while let Some(curr) = cursor {
        if curr == node {
            return true;
        }
        cursor = parent_of[curr];
    }
    false
}

fn materialize_node(idx: usize, staged: &[StagedEntry], children_map: &[Vec<usize>]) -> NavNode {
    let entry = &staged[idx];
    let children = children_map[idx]
        .iter()
        .map(|&child_idx| materialize_node(child_idx, staged, children_map))
        .collect();
    NavNode {
        key: entry.key.clone(),
        source: entry.source,
        title: entry.title.clone(),
        original_title: entry.original_title.clone(),
        page: entry.page,
        reading_order: entry.reading_order,
        level: entry.level,
        children,
    }
}

/// Errors returned by [`NavigationStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationError {
    Sqlite(String),
    EmptyTitle,
}

impl fmt::Display for NavigationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(msg) => write!(f, "navigation store error: {msg}"),
            Self::EmptyTitle => write!(f, "navigation title cannot be empty"),
        }
    }
}

impl std::error::Error for NavigationError {}

impl From<rusqlite::Error> for NavigationError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err.to_string())
    }
}

/// SQLite-backed persistence for non-destructive navigation rename and reparent overrides.
pub struct NavigationStore {
    conn: Connection,
}

impl NavigationStore {
    pub fn open(path: &Path) -> Result<Self, NavigationError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| NavigationError::Sqlite(err.to_string()))?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, NavigationError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), NavigationError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS nav_overrides (
                book_id TEXT NOT NULL,
                page INTEGER NOT NULL,
                title_hash TEXT NOT NULL,
                occurrence INTEGER NOT NULL,
                custom_title TEXT,
                parent_page INTEGER,
                parent_title_hash TEXT,
                parent_occurrence INTEGER,
                force_root INTEGER NOT NULL DEFAULT 0,
                level_override INTEGER,
                updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
                PRIMARY KEY (book_id, page, title_hash, occurrence)
            );",
        )?;
        Ok(())
    }

    /// Persists an in-place title rename without mutating the source book file.
    pub fn rename(
        &self,
        book_id: &str,
        key: &StableNavKey,
        new_title: &str,
    ) -> Result<(), NavigationError> {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return Err(NavigationError::EmptyTitle);
        }
        let existing = self.get_override(book_id, key)?;
        let merged = NavOverride {
            key: key.clone(),
            custom_title: Some(trimmed.to_string()),
            parent_key: existing.as_ref().and_then(|ov| ov.parent_key.clone()),
            force_root: existing.as_ref().is_some_and(|ov| ov.force_root),
            level_override: existing.and_then(|ov| ov.level_override),
        };
        self.upsert_override(book_id, &merged)
    }

    /// Persists an in-place reparent override (or promotes to root when `force_root` is true).
    pub fn reparent(
        &self,
        book_id: &str,
        key: &StableNavKey,
        parent: Option<&StableNavKey>,
        force_root: bool,
    ) -> Result<(), NavigationError> {
        let existing = self.get_override(book_id, key)?;
        let merged = NavOverride {
            key: key.clone(),
            custom_title: existing.as_ref().and_then(|ov| ov.custom_title.clone()),
            parent_key: if force_root { None } else { parent.cloned() },
            force_root,
            level_override: existing.and_then(|ov| ov.level_override),
        };
        self.upsert_override(book_id, &merged)
    }

    /// Persists an explicit heading depth override.
    pub fn set_level(
        &self,
        book_id: &str,
        key: &StableNavKey,
        level: Option<u8>,
    ) -> Result<(), NavigationError> {
        let existing = self.get_override(book_id, key)?;
        let merged = NavOverride {
            key: key.clone(),
            custom_title: existing.as_ref().and_then(|ov| ov.custom_title.clone()),
            parent_key: existing.as_ref().and_then(|ov| ov.parent_key.clone()),
            force_root: existing.as_ref().is_some_and(|ov| ov.force_root),
            level_override: level.map(|lvl| lvl.max(1)),
        };
        self.upsert_override(book_id, &merged)
    }

    /// Removes any user override for `key`.
    pub fn clear_override(&self, book_id: &str, key: &StableNavKey) -> Result<(), NavigationError> {
        self.conn.execute(
            "DELETE FROM nav_overrides
             WHERE book_id = ?1 AND page = ?2 AND title_hash = ?3 AND occurrence = ?4",
            params![book_id, key.page, key.hash_hex(), key.occurrence],
        )?;
        Ok(())
    }

    /// Loads all persisted overrides for `book_id`.
    pub fn load_overrides(&self, book_id: &str) -> Result<Vec<NavOverride>, NavigationError> {
        let mut stmt = self.conn.prepare(
            "SELECT page, title_hash, occurrence, custom_title,
                    parent_page, parent_title_hash, parent_occurrence,
                    force_root, level_override
             FROM nav_overrides
             WHERE book_id = ?1
             ORDER BY page ASC, occurrence ASC",
        )?;
        let rows = stmt.query_map(params![book_id], row_to_override)?;
        let mut out = Vec::new();
        for row in rows {
            if let Some(ov) = row? {
                out.push(ov);
            }
        }
        Ok(out)
    }

    /// Convenience helper that loads overrides for `book_id` and builds the unified tree.
    pub fn build_for_book(
        &self,
        book_id: &str,
        outline: &[NavEntryInput],
        layout_titles: &[NavEntryInput],
        bookmarks: &[NavEntryInput],
    ) -> Result<NavigationTree, NavigationError> {
        let overrides = self.load_overrides(book_id)?;
        Ok(build_navigation_tree(
            outline,
            layout_titles,
            bookmarks,
            &overrides,
        ))
    }

    fn get_override(
        &self,
        book_id: &str,
        key: &StableNavKey,
    ) -> Result<Option<NavOverride>, NavigationError> {
        let mut stmt = self.conn.prepare(
            "SELECT page, title_hash, occurrence, custom_title,
                    parent_page, parent_title_hash, parent_occurrence,
                    force_root, level_override
             FROM nav_overrides
             WHERE book_id = ?1 AND page = ?2 AND title_hash = ?3 AND occurrence = ?4",
        )?;
        let row = stmt
            .query_row(
                params![book_id, key.page, key.hash_hex(), key.occurrence],
                row_to_override,
            )
            .optional()?;
        Ok(row.flatten())
    }

    fn upsert_override(&self, book_id: &str, ov: &NavOverride) -> Result<(), NavigationError> {
        let (p_page, p_hash, p_occ) = match &ov.parent_key {
            Some(p) => (Some(p.page), Some(p.hash_hex()), Some(p.occurrence)),
            None => (None, None, None),
        };
        self.conn.execute(
            "INSERT INTO nav_overrides (
                book_id, page, title_hash, occurrence, custom_title,
                parent_page, parent_title_hash, parent_occurrence,
                force_root, level_override, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, unixepoch())
             ON CONFLICT(book_id, page, title_hash, occurrence) DO UPDATE SET
                custom_title = excluded.custom_title,
                parent_page = excluded.parent_page,
                parent_title_hash = excluded.parent_title_hash,
                parent_occurrence = excluded.parent_occurrence,
                force_root = excluded.force_root,
                level_override = excluded.level_override,
                updated_at = unixepoch()",
            params![
                book_id,
                ov.key.page,
                ov.key.hash_hex(),
                ov.key.occurrence,
                ov.custom_title,
                p_page,
                p_hash,
                p_occ,
                i32::from(ov.force_root),
                ov.level_override.map(i32::from),
            ],
        )?;
        Ok(())
    }
}

fn row_to_override(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<NavOverride>> {
    let page: u32 = row.get(0)?;
    let hash_hex: String = row.get(1)?;
    let occurrence: u32 = row.get(2)?;
    let Some(key) = StableNavKey::from_hex(page, &hash_hex, occurrence) else {
        return Ok(None);
    };
    let custom_title: Option<String> = row.get(3)?;
    let p_page: Option<u32> = row.get(4)?;
    let p_hash: Option<String> = row.get(5)?;
    let p_occ: Option<u32> = row.get(6)?;
    let parent_key = match (p_page, p_hash, p_occ) {
        (Some(pp), Some(ph), Some(po)) => StableNavKey::from_hex(pp, &ph, po),
        _ => None,
    };
    let force_root: i32 = row.get(7)?;
    let level_override: Option<i32> = row.get(8)?;
    Ok(Some(NavOverride {
        key,
        custom_title,
        parent_key,
        force_root: force_root != 0,
        level_override: level_override.and_then(|v| u8::try_from(v).ok()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_outline_layout_titles_and_bookmarks_in_strict_preorder() {
        let outline = vec![
            NavEntryInput::outline("1. Introduction", 1, 0, 1),
            NavEntryInput::outline("2. Methods", 3, 0, 1),
        ];
        let layout_titles = vec![
            // Duplicate of outline heading on page 1 -> suppressed
            NavEntryInput::layout_title("1.   introduction ", 1, 1, 1, 0.12),
            // New subheading discovered by layout analysis in right column of page 2
            NavEntryInput::layout_title("1.1 Background", 2, 4, 2, 0.20),
            // Earlier left-column subheading on page 2
            NavEntryInput::layout_title("1.0 Motivation", 2, 1, 2, 0.50),
        ];
        let bookmarks = vec![NavEntryInput::bookmark("Key insight", 2, 5, 0.70)];

        let tree = build_navigation_tree(&outline, &layout_titles, &bookmarks, &[]);
        assert!(tree.is_strictly_preorder_sorted());

        let flat: Vec<&str> = tree
            .flatten_preorder()
            .into_iter()
            .map(|n| n.title.as_str())
            .collect();
        assert_eq!(
            flat,
            vec![
                "1. Introduction",
                "1.0 Motivation",
                "1.1 Background",
                "Key insight",
                "2. Methods",
            ]
        );
        // Bookmark attached under "1.1 Background"
        assert_eq!(tree.roots.len(), 2);
        assert_eq!(tree.roots[0].children.len(), 2);
        assert_eq!(tree.roots[0].children[1].children.len(), 1);
        assert_eq!(tree.roots[0].children[1].children[0].title, "Key insight");
    }

    #[test]
    fn sqlite_rename_and_reparent_survive_reparse_via_stable_key() {
        let Ok(store) = NavigationStore::open_in_memory() else {
            panic!("failed to open in-memory NavigationStore");
        };

        let initial_layout = vec![
            NavEntryInput::layout_title("Overview", 1, 0, 1, 0.10),
            NavEntryInput::layout_title("Summary", 1, 2, 1, 0.40),
            NavEntryInput::layout_title("Summary", 1, 5, 1, 0.80),
        ];
        let tree1 = match store.build_for_book("book-42", &[], &initial_layout, &[]) {
            Ok(t) => t,
            Err(err) => panic!("build failed: {err}"),
        };
        assert_eq!(tree1.roots.len(), 3);
        let overview_key = tree1.roots[0].key.clone();
        let second_summary_key = tree1.roots[2].key.clone();
        assert_eq!(second_summary_key.occurrence, 1);

        // User renames the second "Summary" and reparents it under "Overview".
        assert!(store
            .rename("book-42", &second_summary_key, "Closing Summary")
            .is_ok());
        assert!(store
            .reparent("book-42", &second_summary_key, Some(&overview_key), false)
            .is_ok());

        // Simulate a re-parse where whitespace/casing of the heading shifted slightly.
        let reparsed_layout = vec![
            NavEntryInput::layout_title("  overview ", 1, 0, 1, 0.11),
            NavEntryInput::layout_title("SUMMARY", 1, 2, 1, 0.41),
            NavEntryInput::layout_title("summary  ", 1, 6, 1, 0.82),
        ];
        let tree2 = match store.build_for_book("book-42", &[], &reparsed_layout, &[]) {
            Ok(t) => t,
            Err(err) => panic!("rebuild failed: {err}"),
        };
        assert!(tree2.is_strictly_preorder_sorted());
        assert_eq!(tree2.roots.len(), 2);
        assert_eq!(tree2.roots[0].children.len(), 1);
        assert_eq!(tree2.roots[0].children[0].title, "Closing Summary");
        assert_eq!(tree2.roots[0].children[0].original_title, "summary");
    }

    #[test]
    fn cyclic_reparent_override_is_safely_ignored() {
        let entries = vec![
            NavEntryInput::outline("Chapter 1", 1, 0, 1),
            NavEntryInput::outline("Section 1.1", 2, 0, 2),
        ];
        let ch1 = StableNavKey::from_title(1, "Chapter 1", 0);
        let sec1 = StableNavKey::from_title(2, "Section 1.1", 0);

        // Attempt to reparent Chapter 1 under its own child Section 1.1.
        let overrides = vec![NavOverride {
            key: ch1.clone(),
            custom_title: None,
            parent_key: Some(sec1),
            force_root: false,
            level_override: None,
        }];

        let tree = build_navigation_tree(&entries, &[], &[], &overrides);
        assert!(tree.is_strictly_preorder_sorted());
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.roots[0].key, ch1);
        assert_eq!(tree.roots[0].children.len(), 1);
    }
}
