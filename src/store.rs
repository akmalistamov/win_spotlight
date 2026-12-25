//! История буфера обмена и полка файлов. Всё только в памяти.

use std::path::{Path, PathBuf};

pub const CLIPS: usize = 10;
pub const SHELF: usize = 30;

/// Новый текст встаёт первым; повтор не создаёт дубликат.
pub fn push_clip(clips: &mut Vec<String>, text: String) -> bool {
    if text.trim().is_empty() || text.len() > 100_000 || clips.first() == Some(&text) {
        return false;
    }
    clips.retain(|c| c != &text);
    clips.insert(0, text);
    clips.truncate(CLIPS);
    true
}

pub fn add_file(shelf: &mut Vec<PathBuf>, path: PathBuf) {
    shelf.retain(|p| p != &path);
    shelf.insert(0, path);
    shelf.truncate(SHELF);
}

pub fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into(), |n| n.to_string_lossy().into())
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} Б"),
        1024..=1_048_575 => format!("{} КБ", bytes / 1024),
        _ => format!("{:.1} МБ", bytes as f64 / 1_048_576.0),
    }
}

/// Файл, который браузер ещё не докачал.
pub fn is_partial(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".crdownload", ".part", ".tmp", ".partial", ".opdownload", ".download"].iter().any(|e| lower.ends_with(e))
        || lower == "desktop.ini"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history() {
        let mut c = Vec::new();
        assert!(!push_clip(&mut c, "  ".into()));
        for i in 0..12 {
            push_clip(&mut c, i.to_string());
        }
        push_clip(&mut c, "5".into());
        assert_eq!(c.len(), CLIPS);
        assert_eq!(&c[..2], ["5", "11"]);
        assert_eq!(c.iter().filter(|x| *x == "5").count(), 1);
    }

    #[test]
    fn files() {
        let mut s = Vec::new();
        add_file(&mut s, "a".into());
        add_file(&mut s, "b".into());
        add_file(&mut s, "a".into());
        assert_eq!(s, [PathBuf::from("a"), PathBuf::from("b")]);
        assert!(is_partial("x.zip.crdownload") && !is_partial("x.zip"));
        assert_eq!((size(5), size(2048), size(1_572_864)), ("5 Б".into(), "2 КБ".into(), "1.5 МБ".into()));
    }
}
