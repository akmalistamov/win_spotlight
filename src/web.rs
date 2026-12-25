//! Поиск в интернете: составляет ссылку, открывает её браузер по умолчанию.

/// Название и начало ссылки для поиска.
pub const ENGINES: [(&str, &str); 3] = [
    ("Google", "https://www.google.com/search?q="),
    ("Яндекс", "https://yandex.ru/search/?text="),
    ("Bing", "https://www.bing.com/search?q="),
];

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Если запрос похож на адрес сайта, возвращает полную ссылку.
pub fn site(query: &str) -> Option<String> {
    if query.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"') {
        return None;
    }
    let lower = query.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(query.to_string());
    }
    let host = lower.split(['/', '?', '#']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let valid = labels.len() >= 2
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let zone = labels.last()?;
    // это имена файлов, а не сайты
    let file = ["exe", "lnk", "msi", "bat", "txt", "js", "py", "rs", "dll"].contains(zone);
    (valid && !file && zone.len() >= 2 && zone.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| format!("https://{query}"))
}

/// Строка в конце списка: подпись и ссылка.
pub fn row(query: &str, engine: usize) -> Option<(String, String, bool)> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    Some(match site(query) {
        Some(url) => (format!("Открыть {query}"), url, true),
        None => (format!("Искать «{query}»"), format!("{}{}", ENGINES[engine].1, encode(query)), false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert_eq!(row("  ", 0), None);
        assert_eq!(row("a b&c", 0).unwrap().1, "https://www.google.com/search?q=a%20b%26c");
        assert_eq!(row("я", 1).unwrap().1, "https://yandex.ru/search/?text=%D1%8F");
        assert_eq!(site("github.com/akmalistamov").unwrap(), "https://github.com/akmalistamov");
        assert_eq!(site("HTTP://a.b").unwrap(), "HTTP://a.b");
        for not_a_site in ["discord", "node.js", "3.14", "a..com", "что.то", r"c:\x.com"] {
            assert_eq!(site(not_a_site), None, "{not_a_site}");
        }
    }
}
