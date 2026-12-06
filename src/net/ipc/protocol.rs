//! 進捗・レポートの単一行エスケープエンコード／デコード。

use crate::model::{ApplyReport, ApplyStepProgress};

pub(crate) fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '|' => out.push_str("%7C"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            match &s[i..i + 3] {
                "%25" => {
                    out.push('%');
                    i += 3;
                    continue;
                }
                "%7C" => {
                    out.push('|');
                    i += 3;
                    continue;
                }
                "%0D" => {
                    out.push('\r');
                    i += 3;
                    continue;
                }
                "%0A" => {
                    out.push('\n');
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn encode_progress_line(p: &ApplyStepProgress) -> String {
    format!(
        "PROGRESS|{}|{}|{}\n",
        p.step_index,
        p.total_steps,
        escape_field(&p.message)
    )
}

pub fn decode_progress_line(line: &str) -> Option<ApplyStepProgress> {
    let mut parts = line.splitn(4, '|');
    if parts.next()? != "PROGRESS" {
        return None;
    }
    let step_index = parts.next()?.parse().ok()?;
    let total_steps = parts.next()?.parse().ok()?;
    let message = unescape_field(parts.next()?);
    Some(ApplyStepProgress {
        step_index,
        total_steps,
        message,
    })
}

pub fn encode_report_line(r: &ApplyReport) -> String {
    let details_joined = r.details.join("\n");
    let snap = r.snapshot_ini.as_deref().unwrap_or("");
    format!(
        "REPORT|{}|{}|{}|{}|{}\n",
        if r.success { "1" } else { "0" },
        if r.rolled_back { "1" } else { "0" },
        escape_field(&r.summary),
        escape_field(&details_joined),
        escape_field(snap)
    )
}

pub fn decode_report_line(line: &str) -> Option<ApplyReport> {
    let mut parts = line.splitn(6, '|');
    if parts.next()? != "REPORT" {
        return None;
    }
    let success = parts.next()? == "1";
    let rolled_back = parts.next()? == "1";
    let summary = unescape_field(parts.next()?);
    let details_raw = unescape_field(parts.next()?);
    let details = if details_raw.is_empty() {
        Vec::new()
    } else {
        details_raw.lines().map(ToString::to_string).collect()
    };
    let snap_raw = unescape_field(parts.next()?);
    let snapshot_ini = if snap_raw.is_empty() {
        None
    } else {
        Some(snap_raw)
    };
    Some(ApplyReport {
        success,
        rolled_back,
        summary,
        details,
        snapshot_ini,
    })
}
