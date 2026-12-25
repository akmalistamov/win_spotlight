//! Список программ из меню «Пуск» и поиск по нему.

use std::{env, path::PathBuf};
use walkdir::WalkDir;

#[derive(Clone)]
pub struct App {
    pub name: String,
    name_lower: String,
    pub path: String,
    /// Строка поиска в интернете, а не программа: тут path это ссылка.
    pub web: Option<&'static str>,
}

impl App {
    pub fn new(name: &str, path: &str) -> Self {
        App { name: name.into(), name_lower: name.to_lowercase(), path: path.into(), web: None }
    }
}

pub fn scan() -> Vec<App> {
    let mut roots = vec![PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs")];
    if let Ok(appdata) = env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut apps = Vec::new();
    for root in roots {
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("lnk") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    apps.push(App::new(stem, &path.to_string_lossy()));
                }
            }
        }
    }
    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    apps.dedup_by(|a, b| a.name_lower == b.name_lower);
    apps
}

/// Сначала названия, начинающиеся с запроса, затем совпадения с начала слова, затем остальные.
pub fn search(apps: &[App], query: &str) -> Vec<App> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, &App)> = apps
        .iter()
        .filter_map(|app| {
            let name = &app.name_lower;
            let rank = if name.starts_with(&q) {
                0
            } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                1
            } else if name.contains(&q) {
                2
            } else {
                return None;
            };
            Some((rank, app))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().take(6).map(|(_, app)| app.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking() {
        let apps: Vec<App> =
            ["Audacity", "Discord", "VS Code", "Codeblocks"].iter().map(|n| App::new(n, "")).collect();
        let names: Vec<String> = search(&apps, " CO ").into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["Codeblocks", "VS Code", "Discord"]);
        assert!(search(&apps, "  ").is_empty());
    }
}
