use super::*;
pub fn load_lists(path: &Path) -> Vec<StoredList> {
    read_settings(path)
        .lists
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            if row.label.is_empty() {
                return None;
            }
            let color = parse_hex(&row.color).unwrap_or(0x008E_8E93);
            Some(StoredList {
                label: row.label,
                count: row.count,
                color,
            })
        })
        .collect()
}

pub fn load_chat(path: &Path) -> Vec<StoredChat> {
    read_settings(path)
        .chat
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            if row.text.is_empty() {
                return None;
            }
            Some(StoredChat {
                kind: row.kind,
                text: row.text,
            })
        })
        .collect()
}

pub fn store_form_chrome(
    path: &Path,
    lists: &[StoredList],
    chat: &[StoredChat],
) -> Result<(), String> {
    let mut settings = read_settings(path);
    if settings.lists.is_none() {
        settings.lists = Some(lists.iter().map(StoredListRow::from_list).collect());
    }
    if settings.chat.is_none() {
        settings.chat = Some(chat.iter().map(StoredChatRow::from_chat).collect());
    }
    write_settings(path, &settings)
}

pub(super) fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}
