//! Benchmark schema v1 validation, merging, privacy check, and comparison.
//!
//! Pure standard library + `anyhow` (no extra Cargo dependencies allowed in S00).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number { raw: String, val: f64, is_int: bool },
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number { val, .. } => Some(*val),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number { raw, val, is_int } if *is_int => {
                raw.parse::<i64>().ok().or(Some(*val as i64))
            }
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object()?
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self {
            bytes: trimmed.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue> {
        match self.peek() {
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'"') => self.parse_string().map(JsonValue::Str),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_object(),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(other) => bail!(
                "unexpected JSON byte `{}` at offset {}",
                other as char,
                self.pos
            ),
            None => bail!("unexpected end of JSON input at offset {}", self.pos),
        }
    }

    fn parse_literal(&mut self, expected: &[u8], out: JsonValue) -> Result<JsonValue> {
        self.skip_ws();
        let end = self.pos + expected.len();
        if self.bytes.get(self.pos..end) == Some(expected) {
            self.pos = end;
            Ok(out)
        } else {
            bail!("invalid JSON literal near offset {}", self.pos);
        }
    }

    fn parse_string(&mut self) -> Result<String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            bail!("expected `\"` at offset {}", self.pos);
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .context("unterminated escape in JSON string")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex_slice = self
                            .bytes
                            .get(self.pos..self.pos + 4)
                            .context("truncated \\uXXXX escape")?;
                        let hex_str =
                            std::str::from_utf8(hex_slice).context("non-UTF8 \\uXXXX escape")?;
                        let code = u16::from_str_radix(hex_str, 16)
                            .context("invalid hex in \\uXXXX escape")?;
                        self.pos += 4;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            let lo_slice = self
                                .bytes
                                .get(self.pos + 2..self.pos + 6)
                                .context("truncated UTF-16 surrogate escape")?;
                            let lo_str = std::str::from_utf8(lo_slice)
                                .context("non-UTF8 surrogate escape")?;
                            let lo = u16::from_str_radix(lo_str, 16)
                                .context("invalid hex in surrogate escape")?;
                            self.pos += 6;
                            let combined = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(lo) - 0xDC00));
                            let ch = char::from_u32(combined)
                                .context("invalid Unicode surrogate pair")?;
                            out.push(ch);
                        } else {
                            let ch = char::from_u32(u32::from(code))
                                .context("invalid Unicode codepoint in \\uXXXX")?;
                            out.push(ch);
                        }
                    }
                    other => bail!("unsupported JSON escape `\\{}`", other as char),
                }
            } else if b < 0x20 {
                bail!(
                    "unescaped control byte in JSON string at offset {}",
                    self.pos
                );
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let cur = self.bytes[self.pos];
                    if cur == b'"' || cur == b'\\' || cur < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                    .context("invalid UTF-8 inside JSON string")?;
                out.push_str(chunk);
            }
        }
        bail!("unterminated JSON string");
    }

    fn parse_number(&mut self) -> Result<JsonValue> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == digits_start {
            bail!("expected digit in JSON number at offset {}", start);
        }
        let mut is_int = true;
        if self.bytes.get(self.pos) == Some(&b'.') {
            is_int = false;
            self.pos += 1;
            let frac_start = self.pos;
            while let Some(&b) = self.bytes.get(self.pos) {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == frac_start {
                bail!("expected fractional digits at offset {}", start);
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            is_int = false;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(&b) = self.bytes.get(self.pos) {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == exp_start {
                bail!("expected exponent digits at offset {}", start);
            }
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .context("invalid UTF-8 in number")?
            .to_string();
        let val = raw
            .parse::<f64>()
            .with_context(|| format!("invalid JSON number `{}`", raw))?;
        if !val.is_finite() {
            bail!("non-finite JSON number `{}`", raw);
        }
        Ok(JsonValue::Number { raw, val, is_int })
    }

    fn parse_array(&mut self) -> Result<JsonValue> {
        self.skip_ws();
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => bail!("expected `,` or `]` in JSON array at offset {}", self.pos),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue> {
        self.skip_ws();
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            let key = self.parse_string()?;
            match self.peek() {
                Some(b':') => self.pos += 1,
                _ => bail!("expected `:` after key `{}` at offset {}", key, self.pos),
            }
            let val = self.parse_value()?;
            entries.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => bail!("expected `,` or `}}` in JSON object at offset {}", self.pos),
            }
        }
    }
}

pub fn parse_json(input: &str) -> Result<JsonValue> {
    let mut parser = JsonParser::new(input);
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        bail!(
            "trailing characters after JSON document at offset {}",
            parser.pos
        );
    }
    Ok(val)
}

fn push_escaped_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_json_pretty(out: &mut String, val: &JsonValue, indent: usize) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number { raw, .. } => out.push_str(raw),
        JsonValue::Str(s) => push_escaped_json_str(out, s),
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (idx, item) in items.iter().enumerate() {
                out.push_str(&"  ".repeat(indent + 1));
                write_json_pretty(out, item, indent + 1);
                if idx + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&"  ".repeat(indent));
            out.push(']');
        }
        JsonValue::Object(entries) => {
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (idx, (k, v)) in entries.iter().enumerate() {
                out.push_str(&"  ".repeat(indent + 1));
                push_escaped_json_str(out, k);
                out.push_str(": ");
                write_json_pretty(out, v, indent + 1);
                if idx + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&"  ".repeat(indent));
            out.push('}');
        }
    }
}

pub fn to_json_pretty(val: &JsonValue) -> String {
    let mut out = String::new();
    write_json_pretty(&mut out, val, 0);
    out.push('\n');
    out
}

fn req_field<'a>(obj: &'a JsonValue, key: &str, ctx: &str) -> Result<&'a JsonValue> {
    obj.get(key)
        .with_context(|| format!("missing required field `{}.{}`", ctx, key))
}

fn req_nonempty_str<'a>(obj: &'a JsonValue, key: &str, ctx: &str) -> Result<&'a str> {
    let s = req_field(obj, key, ctx)?
        .as_str()
        .with_context(|| format!("field `{}.{}` must be a string", ctx, key))?;
    if s.trim().is_empty() {
        bail!("field `{}.{}` must not be empty", ctx, key);
    }
    Ok(s)
}

fn req_enum<'a>(obj: &'a JsonValue, key: &str, allowed: &[&str], ctx: &str) -> Result<&'a str> {
    let s = req_nonempty_str(obj, key, ctx)?;
    if !allowed.contains(&s) {
        bail!(
            "field `{}.{}` has invalid value `{}` (allowed: {:?})",
            ctx,
            key,
            s,
            allowed
        );
    }
    Ok(s)
}

fn req_int(obj: &JsonValue, key: &str, min: Option<i64>, ctx: &str) -> Result<i64> {
    let v = req_field(obj, key, ctx)?
        .as_i64()
        .with_context(|| format!("field `{}.{}` must be an integer", ctx, key))?;
    if let Some(m) = min {
        if v < m {
            bail!("field `{}.{}` must be >= {}, got {}", ctx, key, m, v);
        }
    }
    Ok(v)
}

fn req_num(obj: &JsonValue, key: &str, min: f64, max: Option<f64>, ctx: &str) -> Result<f64> {
    let v = req_field(obj, key, ctx)?
        .as_f64()
        .with_context(|| format!("field `{}.{}` must be a number", ctx, key))?;
    if v < min {
        bail!("field `{}.{}` must be >= {}, got {}", ctx, key, min, v);
    }
    if let Some(mx) = max {
        if v > mx {
            bail!("field `{}.{}` must be <= {}, got {}", ctx, key, mx, v);
        }
    }
    Ok(v)
}

fn contains_windows_drive_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if i + 2 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
        {
            return true;
        }
        if i + 1 < bytes.len() && bytes[i] == b'\\' && bytes[i + 1] == b'\\' {
            return true;
        }
    }
    let lower = s.to_ascii_lowercase();
    lower.contains("\\users\\") || lower.contains("/users/")
}

fn check_privacy_recursive(val: &JsonValue, path: &str, forbidden_terms: &[String]) -> Result<()> {
    match val {
        JsonValue::Str(s) => {
            if contains_windows_drive_path(s) {
                bail!(
                    "privacy violation at `{}`: string contains filesystem path",
                    path
                );
            }
            let lower = s.to_ascii_lowercase();
            for term in forbidden_terms {
                let needle = term.trim().to_ascii_lowercase();
                if needle.len() >= 2 && lower.contains(&needle) {
                    bail!(
                        "privacy violation at `{}`: string contains forbidden host/user identifier",
                        path
                    );
                }
            }
            Ok(())
        }
        JsonValue::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                check_privacy_recursive(item, &format!("{}[{}]", path, idx), forbidden_terms)?;
            }
            Ok(())
        }
        JsonValue::Object(entries) => {
            for (k, v) in entries {
                check_privacy_recursive(v, &format!("{}.{}", path, k), forbidden_terms)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn default_host_forbidden_terms() -> Vec<String> {
    let mut terms = Vec::new();
    for var in ["COMPUTERNAME", "USERNAME"] {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                terms.push(val);
            }
        }
    }
    terms
}

fn is_valid_run_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 15
        && b[8] == b'-'
        && b[..8].iter().all(|c| c.is_ascii_digit())
        && b[9..].iter().all(|c| c.is_ascii_digit())
}

pub fn validate_bench_value_with_forbidden(
    root: &JsonValue,
    forbidden_terms: &[String],
) -> Result<()> {
    if root.as_object().is_none() {
        bail!("root of bench-result.json must be a JSON object");
    }

    let schema_ver = req_int(root, "schema_version", Some(1), "root")?;
    if schema_ver != 1 {
        bail!("unsupported schema_version `{}`, expected 1", schema_ver);
    }

    let run_id = req_nonempty_str(root, "run_id", "root")?;
    if !is_valid_run_id(run_id) {
        bail!("`root.run_id` must match YYYYMMDD-HHMMSS, got `{}`", run_id);
    }
    let _created_at = req_int(root, "created_at", Some(0), "root")?;
    let _machine_label = req_nonempty_str(root, "machine_label", "root")?;

    let app = req_field(root, "app", "root")?;
    let _ = req_nonempty_str(app, "name", "app")?;
    let _ = req_nonempty_str(app, "version", "app")?;
    let _ = req_nonempty_str(app, "git_commit", "app")?;

    let machine = req_field(root, "machine", "root")?;
    let _ = req_nonempty_str(machine, "os_version", "machine")?;
    let _ = req_nonempty_str(machine, "cpu_model", "machine")?;
    let phys = req_int(machine, "cpu_cores_physical", Some(1), "machine")?;
    let _logical = req_int(machine, "cpu_cores_logical", Some(phys), "machine")?;
    let _ = req_num(machine, "ram_total_mb", 1.0, None, "machine")?;
    let _ = req_enum(
        machine,
        "disk_type",
        &["ssd", "hdd", "nvme", "unknown"],
        "machine",
    )?;
    let _ = req_nonempty_str(machine, "fs", "machine")?;
    let _ = req_num(machine, "volume_total_gb", 0.0, None, "machine")?;
    let _ = req_num(machine, "volume_used_gb", 0.0, None, "machine")?;
    let _ = req_nonempty_str(machine, "power_plan", "machine")?;
    let _ = req_enum(machine, "av_realtime", &["on", "off", "unknown"], "machine")?;

    let runs = req_field(root, "runs", "root")?
        .as_array()
        .context("`root.runs` must be an array")?;
    if runs.is_empty() {
        bail!("`root.runs` must contain at least one run entry");
    }

    let mut seen_scenarios = BTreeSet::new();
    for (idx, run) in runs.iter().enumerate() {
        let ctx = format!("runs[{}]", idx);
        let scenario = req_enum(run, "scenario", &["A", "B", "C", "D", "E", "F"], &ctx)?;
        seen_scenarios.insert(scenario.to_string());
        let _ = req_int(run, "run_index", Some(1), &ctx)?;
        let status = req_enum(run, "status", &["ok", "failed", "timeout"], &ctx)?;
        let _ = req_enum(run, "cache_state", &["cold", "warm", "unknown"], &ctx)?;

        let _ = req_num(run, "ram_private_peak_mb_total", 0.0, None, &ctx)?;
        let _ = req_num(run, "ram_working_set_peak_mb_total", 0.0, None, &ctx)?;
        let _ = req_num(run, "cpu_avg_pct", 0.0, Some(100.0), &ctx)?;
        let _ = req_num(run, "cpu_peak_pct", 0.0, Some(100.0), &ctx)?;
        let _ = req_num(run, "disk_read_mb_total", 0.0, None, &ctx)?;
        let _ = req_num(run, "disk_active_pct_avg", 0.0, Some(100.0), &ctx)?;
        let _ = req_num(run, "disk_reads_per_sec_peak", 0.0, None, &ctx)?;

        let procs = req_field(run, "ram_by_process", &ctx)?
            .as_array()
            .with_context(|| format!("`{}.ram_by_process` must be an array", ctx))?;
        for (pidx, proc_item) in procs.iter().enumerate() {
            let pctx = format!("{}.ram_by_process[{}]", ctx, pidx);
            let _ = req_nonempty_str(proc_item, "name", &pctx)?;
            let _ = req_int(proc_item, "pid", Some(0), &pctx)?;
            let _ = req_num(proc_item, "private_peak_mb", 0.0, None, &pctx)?;
        }

        if let Some(notes) = run.get("notes") {
            if notes.as_str().is_none() {
                bail!("`{}.notes` must be a string when present", ctx);
            }
        }

        if status == "ok" && matches!(scenario, "A" | "B" | "C" | "F") {
            let _ = req_num(run, "t_first_feedback_ms", 0.0, None, &ctx)?;
            let _ = req_num(run, "t_scan_total_ms", 0.0, None, &ctx)?;
            let _ = req_int(run, "entries_files", Some(0), &ctx)?;
            let _ = req_int(run, "entries_dirs", Some(0), &ctx)?;
            let _ = req_int(run, "bytes_total", Some(0), &ctx)?;
            let _ = req_int(run, "errors_count", Some(0), &ctx)?;
        }

        if scenario == "D" {
            let _ = req_enum(run, "ui_janky", &["yes", "no", "unknown"], &ctx)?;
            if status == "ok" {
                let _ = req_num(run, "t_treemap_ready_ms", 0.0, None, &ctx)?;
            }
        }
    }

    let summary = req_field(root, "summary", "root")?;
    if summary.as_object().is_none() {
        bail!("`root.summary` must be an object");
    }
    for sc in &seen_scenarios {
        let sc_obj = req_field(summary, sc, "summary")?;
        let sctx = format!("summary.{}", sc);
        let _ = req_int(sc_obj, "runs_total", Some(1), &sctx)?;
        let _ = req_int(sc_obj, "runs_ok", Some(0), &sctx)?;
        for stat_key in ["median", "min", "max"] {
            if req_field(sc_obj, stat_key, &sctx)?.as_object().is_none() {
                bail!("`{}.{}` must be an object", sctx, stat_key);
            }
        }
    }

    let overhead = req_field(root, "sampler_overhead", "root")?;
    let _ = req_num(
        overhead,
        "cpu_avg_pct",
        0.0,
        Some(100.0),
        "sampler_overhead",
    )?;
    let _ = req_num(overhead, "ram_mb", 0.0, None, "sampler_overhead")?;

    check_privacy_recursive(root, "root", forbidden_terms)?;
    Ok(())
}

pub fn validate_bench_str(json_str: &str) -> Result<JsonValue> {
    let val = parse_json(json_str)?;
    let terms = default_host_forbidden_terms();
    validate_bench_value_with_forbidden(&val, &terms)?;
    Ok(val)
}

fn compute_summary_for_runs(runs: &[JsonValue]) -> JsonValue {
    let mut by_sc: BTreeMap<String, Vec<&JsonValue>> = BTreeMap::new();
    for run in runs {
        if let Some(sc) = run.get("scenario").and_then(JsonValue::as_str) {
            by_sc.entry(sc.to_string()).or_default().push(run);
        }
    }

    let mut summary_entries = Vec::new();
    for (sc, sc_runs) in by_sc {
        let ok_runs: Vec<&JsonValue> = sc_runs
            .iter()
            .copied()
            .filter(|r| r.get("status").and_then(JsonValue::as_str) == Some("ok"))
            .collect();

        let mut metric_keys: Vec<&str> = Vec::new();
        if matches!(sc.as_str(), "A" | "B" | "C") {
            metric_keys.extend(["t_first_feedback_ms", "t_scan_total_ms"]);
        } else if sc == "D" {
            metric_keys.push("t_treemap_ready_ms");
        }
        metric_keys.extend([
            "ram_private_peak_mb_total",
            "ram_working_set_peak_mb_total",
            "cpu_avg_pct",
            "cpu_peak_pct",
            "disk_read_mb_total",
            "disk_active_pct_avg",
            "disk_reads_per_sec_peak",
        ]);

        let mut med_entries = Vec::new();
        let mut min_entries = Vec::new();
        let mut max_entries = Vec::new();

        for key in metric_keys {
            let mut vals: Vec<f64> = ok_runs
                .iter()
                .filter_map(|r| r.get(key).and_then(JsonValue::as_f64))
                .collect();
            if vals.is_empty() {
                continue;
            }
            vals.sort_by(f64::total_cmp);
            let n = vals.len();
            let min_v = vals[0];
            let max_v = vals[n - 1];
            let med_v = if n % 2 == 1 {
                vals[n / 2]
            } else {
                (vals[n / 2 - 1] + vals[n / 2]) / 2.0
            };
            med_entries.push((key.to_string(), num_round2(med_v)));
            min_entries.push((key.to_string(), num_round2(min_v)));
            max_entries.push((key.to_string(), num_round2(max_v)));
        }

        let sc_obj = JsonValue::Object(vec![
            (
                "runs_total".to_string(),
                JsonValue::Number {
                    raw: sc_runs.len().to_string(),
                    val: sc_runs.len() as f64,
                    is_int: true,
                },
            ),
            (
                "runs_ok".to_string(),
                JsonValue::Number {
                    raw: ok_runs.len().to_string(),
                    val: ok_runs.len() as f64,
                    is_int: true,
                },
            ),
            ("median".to_string(), JsonValue::Object(med_entries)),
            ("min".to_string(), JsonValue::Object(min_entries)),
            ("max".to_string(), JsonValue::Object(max_entries)),
        ]);
        summary_entries.push((sc, sc_obj));
    }

    JsonValue::Object(summary_entries)
}

fn num_round2(v: f64) -> JsonValue {
    let rounded = (v * 100.0).round() / 100.0;
    let raw = format!("{:.2}", rounded);
    JsonValue::Number {
        val: rounded,
        raw,
        is_int: false,
    }
}

pub fn merge_bench_values(docs: &[JsonValue]) -> Result<JsonValue> {
    let first = docs.first().context("no benchmark documents to merge")?;
    let base_label = first
        .get("machine_label")
        .and_then(JsonValue::as_str)
        .context("missing machine_label")?;

    let mut all_runs = Vec::new();
    for doc in docs {
        let label = doc
            .get("machine_label")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        if label != base_label {
            bail!(
                "cannot merge files with different machine_label (`{}` vs `{}`)",
                base_label,
                label
            );
        }
        if let Some(runs) = doc.get("runs").and_then(JsonValue::as_array) {
            all_runs.extend(runs.iter().cloned());
        }
    }

    let summary = compute_summary_for_runs(&all_runs);
    let mut entries = first.as_object().context("root must be object")?.to_vec();
    for (k, v) in &mut entries {
        if k == "runs" {
            *v = JsonValue::Array(all_runs.clone());
        } else if k == "summary" {
            *v = summary.clone();
        }
    }
    Ok(JsonValue::Object(entries))
}

pub fn format_bench_comparison(a: &JsonValue, b: &JsonValue) -> Result<String> {
    let label_a = a
        .get("machine_label")
        .and_then(JsonValue::as_str)
        .unwrap_or("A");
    let label_b = b
        .get("machine_label")
        .and_then(JsonValue::as_str)
        .unwrap_or("B");

    let sum_a = req_field(a, "summary", "baseline")?;
    let sum_b = req_field(b, "summary", "target")?;

    let mut scenarios = BTreeSet::new();
    if let Some(entries) = sum_a.as_object() {
        for (k, _) in entries {
            scenarios.insert(k.clone());
        }
    }
    if let Some(entries) = sum_b.as_object() {
        for (k, _) in entries {
            scenarios.insert(k.clone());
        }
    }

    let mut out = String::new();
    let _ = writeln!(out, "Compare: {} (A) vs {} (B)", label_a, label_b);
    let _ = writeln!(
        out,
        "{:<10} {:<30} {:>12} {:>12} {:>12} {:>10}",
        "Scenario", "Metric (median)", "A", "B", "Delta", "Delta %"
    );
    let _ = writeln!(out, "{}", "-".repeat(90));

    let ordered_metrics = [
        "t_first_feedback_ms",
        "t_scan_total_ms",
        "t_treemap_ready_ms",
        "ram_private_peak_mb_total",
        "ram_working_set_peak_mb_total",
        "cpu_avg_pct",
        "cpu_peak_pct",
        "disk_read_mb_total",
        "disk_active_pct_avg",
        "disk_reads_per_sec_peak",
    ];

    for sc in scenarios {
        let med_a = sum_a.get(&sc).and_then(|o| o.get("median"));
        let med_b = sum_b.get(&sc).and_then(|o| o.get("median"));
        for metric in ordered_metrics {
            let va = med_a
                .and_then(|m| m.get(metric))
                .and_then(JsonValue::as_f64);
            let vb = med_b
                .and_then(|m| m.get(metric))
                .and_then(JsonValue::as_f64);
            let (Some(va), Some(vb)) = (va, vb) else {
                continue;
            };
            let delta = vb - va;
            let pct_str = if va.abs() > f64::EPSILON {
                format!("{:+.2}%", (delta / va) * 100.0)
            } else {
                "n/a".to_string()
            };
            let _ = writeln!(
                out,
                "{:<10} {:<30} {:>12.2} {:>12.2} {:>+12.2} {:>10}",
                sc, metric, va, vb, delta, pct_str
            );
        }
    }

    Ok(out)
}

pub fn run_bench_validate(args: &[String]) -> Result<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut merge_out: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--merge" {
            let Some(next) = args.get(i + 1) else {
                bail!("--merge requires an output file path");
            };
            merge_out = Some(PathBuf::from(next));
            i += 2;
        } else {
            files.push(PathBuf::from(&args[i]));
            i += 1;
        }
    }

    if files.is_empty() {
        bail!("Usage: cargo xtask bench-validate <file...> [--merge <out.json>]");
    }

    let mut parsed_docs = Vec::with_capacity(files.len());
    for path in &files {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read `{}`", path.display()))?;
        let val = validate_bench_str(&raw)
            .with_context(|| format!("validation failed for `{}`", path.display()))?;
        println!("VALID: {}", path.display());
        parsed_docs.push(val);
    }

    if let Some(out_path) = merge_out {
        let merged = merge_bench_values(&parsed_docs)?;
        let terms = default_host_forbidden_terms();
        validate_bench_value_with_forbidden(&merged, &terms)?;
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(&out_path, to_json_pretty(&merged))
            .with_context(|| format!("failed to write merged JSON to `{}`", out_path.display()))?;
        println!("MERGED & VALIDATED: {}", out_path.display());
    }

    Ok(())
}

pub fn run_bench_compare(args: &[String]) -> Result<()> {
    if args.len() != 2 {
        bail!("Usage: cargo xtask bench-compare <a.json> <b.json>");
    }
    let path_a = Path::new(&args[0]);
    let path_b = Path::new(&args[1]);
    let raw_a = std::fs::read_to_string(path_a)
        .with_context(|| format!("failed to read `{}`", path_a.display()))?;
    let raw_b = std::fs::read_to_string(path_b)
        .with_context(|| format!("failed to read `{}`", path_b.display()))?;

    let val_a = validate_bench_str(&raw_a)
        .with_context(|| format!("invalid baseline file `{}`", path_a.display()))?;
    let val_b = validate_bench_str(&raw_b)
        .with_context(|| format!("invalid comparison file `{}`", path_b.display()))?;

    let report = format_bench_comparison(&val_a, &val_b)?;
    println!("{}", report);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bench_json(scan_total_ms: f64, ram_mb: f64) -> String {
        format!(
            r#"{{
  "schema_version": 1,
  "run_id": "20261111-140000",
  "created_at": 1794380400,
  "machine_label": "pc-chinh",
  "app": {{
    "name": "MyOffice",
    "version": "1.0.0",
    "git_commit": "abc1234"
  }},
  "machine": {{
    "os_version": "Windows 11",
    "cpu_model": "Intel i5",
    "cpu_cores_physical": 10,
    "cpu_cores_logical": 12,
    "ram_total_mb": 16068.7,
    "disk_type": "nvme",
    "fs": "NTFS",
    "volume_total_gb": 357.32,
    "volume_used_gb": 267.24,
    "power_plan": "Balanced",
    "av_realtime": "on"
  }},
  "runs": [
    {{
      "scenario": "A",
      "run_index": 1,
      "status": "ok",
      "cache_state": "cold",
      "t_first_feedback_ms": 120.0,
      "t_scan_total_ms": {scan_total_ms:.2},
      "entries_files": 50000,
      "entries_dirs": 4000,
      "bytes_total": 1073741824,
      "errors_count": 2,
      "ram_private_peak_mb_total": {ram_mb:.2},
      "ram_working_set_peak_mb_total": 310.0,
      "ram_by_process": [
        {{ "name": "MyOffice", "pid": 1001, "private_peak_mb": 45.0 }},
        {{ "name": "msedgewebview2", "pid": 1002, "private_peak_mb": 155.0 }}
      ],
      "cpu_avg_pct": 18.5,
      "cpu_peak_pct": 42.0,
      "disk_read_mb_total": 90.0,
      "disk_active_pct_avg": 25.0,
      "disk_reads_per_sec_peak": 850.0
    }},
    {{
      "scenario": "D",
      "run_index": 1,
      "status": "ok",
      "cache_state": "warm",
      "t_treemap_ready_ms": 85.0,
      "ram_private_peak_mb_total": {ram_mb:.2},
      "ram_working_set_peak_mb_total": 310.0,
      "ram_by_process": [
        {{ "name": "MyOffice", "pid": 1001, "private_peak_mb": 45.0 }}
      ],
      "cpu_avg_pct": 5.0,
      "cpu_peak_pct": 12.0,
      "disk_read_mb_total": 0.0,
      "disk_active_pct_avg": 0.0,
      "disk_reads_per_sec_peak": 0.0,
      "ui_janky": "no"
    }}
  ],
  "summary": {{
    "A": {{
      "runs_total": 1,
      "runs_ok": 1,
      "median": {{
        "t_first_feedback_ms": 120.0,
        "t_scan_total_ms": {scan_total_ms:.2},
        "ram_private_peak_mb_total": {ram_mb:.2}
      }},
      "min": {{ "t_scan_total_ms": {scan_total_ms:.2} }},
      "max": {{ "t_scan_total_ms": {scan_total_ms:.2} }}
    }},
    "D": {{
      "runs_total": 1,
      "runs_ok": 1,
      "median": {{ "t_treemap_ready_ms": 85.0 }},
      "min": {{ "t_treemap_ready_ms": 85.0 }},
      "max": {{ "t_treemap_ready_ms": 85.0 }}
    }}
  }},
  "sampler_overhead": {{
    "cpu_avg_pct": 0.4,
    "ram_mb": 48.0
  }}
}}"#
        )
    }

    #[test]
    fn s00_ac_02_validate_accepts_valid_v1_sample() {
        let raw = sample_bench_json(1000.0, 200.0);
        let parsed = parse_json(&raw).expect("valid sample should parse");
        validate_bench_value_with_forbidden(&parsed, &[]).expect("valid schema v1 should pass");
    }

    #[test]
    fn s00_ac_02_validate_rejects_missing_required_and_wrong_types() {
        let missing_label = sample_bench_json(1000.0, 200.0)
            .replace(r#""machine_label": "pc-chinh","#, r#""machine_label": "","#);
        let parsed = parse_json(&missing_label).expect("parses");
        assert!(validate_bench_value_with_forbidden(&parsed, &[]).is_err());

        let wrong_schema_ver = sample_bench_json(1000.0, 200.0)
            .replace(r#""schema_version": 1"#, r#""schema_version": "1""#);
        let parsed2 = parse_json(&wrong_schema_ver).expect("parses");
        assert!(validate_bench_value_with_forbidden(&parsed2, &[]).is_err());

        let missing_scan_metric =
            sample_bench_json(1000.0, 200.0).replace(r#""entries_files": 50000,"#, "");
        let parsed3 = parse_json(&missing_scan_metric).expect("parses");
        assert!(validate_bench_value_with_forbidden(&parsed3, &[]).is_err());
    }

    #[test]
    fn s00_ac_05_compare_outputs_abs_and_pct_deltas() {
        let a_val = parse_json(&sample_bench_json(1000.0, 200.0)).expect("a");
        let b_val = parse_json(&sample_bench_json(750.0, 150.0)).expect("b");
        let table = format_bench_comparison(&a_val, &b_val).expect("compare succeeds");
        assert!(table.contains("t_scan_total_ms"));
        assert!(table.contains("-250.00"));
        assert!(table.contains("-25.00%"));
        assert!(table.contains("ram_private_peak_mb_total"));
        assert!(table.contains("-50.00"));
    }

    #[test]
    fn s00_ac_07_rejects_private_paths_username_or_hostname() {
        let with_path = sample_bench_json(1000.0, 200.0).replace(
            r#""machine_label": "pc-chinh""#,
            r#""machine_label": "C:\\temp""#,
        );
        let parsed_path = parse_json(&with_path).expect("parses");
        assert!(validate_bench_value_with_forbidden(&parsed_path, &[]).is_err());

        let with_user = sample_bench_json(1000.0, 200.0).replace(
            r#""machine_label": "pc-chinh""#,
            r#""machine_label": "bui-laptop""#,
        );
        let parsed_user = parse_json(&with_user).expect("parses");
        let forbidden = vec!["BUI-LAPTOP".to_string()];
        assert!(validate_bench_value_with_forbidden(&parsed_user, &forbidden).is_err());
    }
}
