//! INI 設定ファイル向けの共通行パーサ・値変換ヘルパー。

/// INI ファイルの 1 行を解釈した結果。
pub(crate) enum IniLine<'a> {
    Section(&'a str),
    KeyValue { key: String, value: &'a str },
}

/// トリム・空行およびコメント行（`#`, `;`）スキップ・セクション判定・`key=val` 分割を行う。
pub(crate) fn parse_ini_line(raw_line: &str) -> Option<IniLine<'_>> {
    let line = raw_line.trim_start_matches('\u{FEFF}').trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
        return None;
    }
    if let Some(rest) = line.strip_prefix('[') {
        return rest
            .strip_suffix(']')
            .map(|inner| IniLine::Section(inner.trim()));
    }
    let (k, v) = line.split_once('=')?;
    Some(IniLine::KeyValue {
        key: k.trim().to_ascii_lowercase(),
        value: v.trim(),
    })
}

/// セクション見出しや無効行を除外して `KeyValue` ペアのみを順次返す。
pub(crate) fn iter_key_values(content: &str) -> impl Iterator<Item = (String, &str)> {
    content.lines().filter_map(|raw| match parse_ini_line(raw) {
        Some(IniLine::KeyValue { key, value }) => Some((key, value)),
        _ => None,
    })
}

pub(crate) fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub(crate) fn sanitize_ini_value(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ini_line_and_helpers() {
        assert!(parse_ini_line("").is_none());
        assert!(parse_ini_line("   # comment").is_none());
        assert!(parse_ini_line("; comment").is_none());
        assert!(parse_ini_line("[unclosed").is_none());
        assert!(parse_ini_line("no_equals").is_none());

        assert!(matches!(
            parse_ini_line("  [ profile.home ] "),
            Some(IniLine::Section("profile.home"))
        ));
        match parse_ini_line("  Window_Width = 1024  ") {
            Some(IniLine::KeyValue { key, value }) => {
                assert_eq!(key, "window_width");
                assert_eq!(value, "1024");
            }
            _ => panic!("expected KeyValue"),
        }

        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("0"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
        assert!(matches!(
            parse_ini_line("\u{FEFF}[profile.bom]"),
            Some(IniLine::Section("profile.bom"))
        ));
        assert_eq!(sanitize_ini_value("a\r\nb\x07c"), "abc");
    }
}
