//! アプリケーション動作設定（`config.ini`）の読み書きモジュール。

use std::fs;
use std::path::Path;

use crate::config::atomic_write_file;
use crate::config::ini::{iter_key_values, parse_bool};
use crate::validation::validate_adapter_guid;

/// アプリケーション設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    pub last_adapter_guid: Option<String>,
    pub show_all_adapters: bool,
    pub sound_enabled: bool,
    pub confirm_before_apply: bool,
    pub auto_rollback_on_failure: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window_x: None,
            window_y: None,
            window_width: 960,
            window_height: 680,
            window_maximized: false,
            last_adapter_guid: None,
            show_all_adapters: false,
            sound_enabled: true,
            confirm_before_apply: true,
            auto_rollback_on_failure: true,
        }
    }
}

impl AppConfig {
    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for (key, val) in iter_key_values(content) {
            match key.as_str() {
                "window_x" => {
                    if let Ok(x) = val.parse::<i32>()
                        && (-32768..=32767).contains(&x)
                    {
                        cfg.window_x = Some(x);
                    }
                }
                "window_y" => {
                    if let Ok(y) = val.parse::<i32>()
                        && (-32768..=32767).contains(&y)
                    {
                        cfg.window_y = Some(y);
                    }
                }
                "window_width" => {
                    if let Ok(w) = val.parse::<i32>()
                        && (780..=7680).contains(&w)
                    {
                        cfg.window_width = w;
                    }
                }
                "window_height" => {
                    if let Ok(h) = val.parse::<i32>()
                        && (540..=7680).contains(&h)
                    {
                        cfg.window_height = h;
                    }
                }
                "window_maximized" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.window_maximized = b;
                    }
                }
                "last_adapter_guid" => {
                    if !val.is_empty() && validate_adapter_guid(val).is_ok() {
                        cfg.last_adapter_guid = Some(val.to_string());
                    }
                }
                "show_all_adapters" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.show_all_adapters = b;
                    }
                }
                "sound_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.sound_enabled = b;
                    }
                }
                "confirm_before_apply" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.confirm_before_apply = b;
                    }
                }
                "auto_rollback_on_failure" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.auto_rollback_on_failure = b;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from("# NetProfile Application Configuration\r\n[Settings]\r\n");
        if let Some(x) = self.window_x {
            out.push_str(&format!("window_x={x}\r\n"));
        }
        if let Some(y) = self.window_y {
            out.push_str(&format!("window_y={y}\r\n"));
        }
        out.push_str(&format!("window_width={}\r\n", self.window_width));
        out.push_str(&format!("window_height={}\r\n", self.window_height));
        out.push_str(&format!("window_maximized={}\r\n", self.window_maximized));
        if let Some(guid) = &self.last_adapter_guid
            && validate_adapter_guid(guid).is_ok()
        {
            out.push_str(&format!("last_adapter_guid={guid}\r\n"));
        }
        out.push_str(&format!("show_all_adapters={}\r\n", self.show_all_adapters));
        out.push_str(&format!("sound_enabled={}\r\n", self.sound_enabled));
        out.push_str(&format!(
            "confirm_before_apply={}\r\n",
            self.confirm_before_apply
        ));
        out.push_str(&format!(
            "auto_rollback_on_failure={}\r\n",
            self.auto_rollback_on_failure
        ));
        out
    }

    pub fn load_from_path(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        atomic_write_file(path, self.serialize().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_roundtrip_and_bounds() {
        let cfg = AppConfig {
            window_x: Some(-1200),
            window_y: Some(80),
            window_width: 1120,
            window_height: 760,
            window_maximized: true,
            last_adapter_guid: Some("{12345678-1234-1234-1234-123456789ABC}".to_string()),
            show_all_adapters: true,
            sound_enabled: false,
            confirm_before_apply: false,
            auto_rollback_on_failure: true,
        };
        let text = cfg.serialize();
        let parsed = AppConfig::parse(&text);
        assert_eq!(parsed, cfg);

        let invalid = "window_width=100\nlast_adapter_guid=BAD_GUID\n";
        let p2 = AppConfig::parse(invalid);
        assert_eq!(p2.window_width, 960);
        assert_eq!(p2.last_adapter_guid, None);
    }
}
