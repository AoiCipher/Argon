//! On-disk file shapes and a patch writer that keeps hand-written TOML intact.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::store::LastCamera;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SessionFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_landmarker: Option<String>,
    pub last_camera: LastCamera,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct KeybindFile {
    pub expressions: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear_all: Option<String>,
}

impl Default for KeybindFile {
    fn default() -> Self {
        Self {
            expressions: BTreeMap::new(),
            clear_all: Some("Ctrl+Shift+Delete".into()),
        }
    }
}

pub(super) fn sibling(settings: &Path, name: &str) -> PathBuf {
    let mut path = settings.to_path_buf();
    path.set_file_name(name);
    path
}

pub(super) fn load_session(path: &Path) -> SessionFile {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn save_session(path: &Path, session: &SessionFile) -> io::Result<()> {
    let text = toml::to_string_pretty(session).map_err(io::Error::other)?;
    write_atomic(path, &text)
}

pub(super) fn load_keybinds(path: &Path) -> KeybindFile {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn save_keybinds(path: &Path, keybinds: &KeybindFile) -> io::Result<()> {
    let mut text = String::from("# Expression keybinds. Keys are \"model id|expression file\".\n");
    text.push_str(&toml::to_string_pretty(keybinds).map_err(io::Error::other)?);
    write_atomic(path, &text)
}

/// Replace only the named keys, append missing ones with their comment, and
/// leave every other byte (including unknown sections and user formatting)
/// where it was. Returns the new text so callers can stage an atomic rename.
pub(super) fn patch_text(
    text: &str,
    updates: &[(&str, String)],
    comments: &BTreeMap<&str, &str>,
    remove_keys: &[&str],
    remove_sections: &[&str],
) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut section = String::new();
    let mut skip_section = false;
    let mut seen_sections = BTreeSet::new();
    let mut seen_keys = BTreeSet::new();
    let mut ends: BTreeMap<String, usize> = BTreeMap::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            flush_section(
                &mut out,
                &section,
                updates,
                comments,
                &mut seen_keys,
                &seen_sections,
                skip_section,
            );
            section = trimmed[1..trimmed.len() - 1].trim().to_owned();
            seen_sections.insert(section.clone());
            skip_section = remove_sections.contains(&section.as_str());
            ends.insert(section.clone(), out.len());
            if !skip_section {
                out.push(line.to_owned());
            }
            continue;
        }
        if skip_section {
            continue;
        }
        let Some((left, right)) = line.split_once('=') else {
            out.push(line.to_owned());
            continue;
        };
        let name = left.trim();
        if name.is_empty() || name.starts_with('#') {
            out.push(line.to_owned());
            continue;
        }
        let key = if section.is_empty() {
            name.to_owned()
        } else {
            format!("{section}.{name}")
        };
        if remove_keys.contains(&key.as_str()) {
            if out
                .last()
                .is_some_and(|previous| previous.trim_start().starts_with("# Setting for "))
            {
                out.pop();
            }
            continue;
        }
        if let Some((_, value)) = updates.iter().find(|(candidate, _)| **candidate == key) {
            if out
                .last()
                .is_some_and(|previous| previous.trim_start().starts_with("# Setting for "))
            {
                out.pop();
            }
            if !out
                .last()
                .is_some_and(|previous| previous.trim_start().starts_with('#'))
            {
                out.push(comment_for(comments, &key, name).to_owned());
            }
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let trailing = right
                .find('#')
                .map(|at| format!(" {}", right[at..].trim_end()))
                .unwrap_or_default();
            out.push(format!("{indent}{name} = {value}{trailing}"));
            seen_keys.insert(key);
        } else {
            out.push(line.to_owned());
        }
        ends.insert(section.clone(), out.len());
    }
    if !skip_section {
        flush_section(
            &mut out,
            &section,
            updates,
            comments,
            &mut seen_keys,
            &seen_sections,
            false,
        );
    }

    // Sections with no lines at all still need their missing keys appended.
    let mut remaining: BTreeSet<String> = updates
        .iter()
        .filter_map(|(key, _)| key.rsplit_once('.').map(|(section, _)| section.to_owned()))
        .collect();
    remaining.insert(String::new());
    for extra in remaining {
        if extra == section || ends.contains_key(&extra) {
            continue;
        }
        let mut holder = Vec::new();
        flush_at_end(&mut holder, &extra, updates, comments, &seen_keys);
        if !holder.is_empty() {
            if !out.last().is_some_and(|line| line.trim().is_empty()) {
                out.push(String::new());
            }
            out.extend(holder);
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

fn flush_section(
    out: &mut Vec<String>,
    section: &str,
    updates: &[(&str, String)],
    comments: &BTreeMap<&str, &str>,
    seen: &mut BTreeSet<String>,
    seen_sections: &BTreeSet<String>,
    skipped: bool,
) {
    if skipped || (section.is_empty() && seen_sections.contains("")) {
        return;
    }
    let mut added_header = false;
    for (key, value) in updates {
        let (key_section, name) = match key.rsplit_once('.') {
            Some((head, tail)) => (head, tail),
            None => ("", *key),
        };
        if key_section != section || seen.contains(*key) {
            continue;
        }
        if !section.is_empty() && !seen_sections.contains(section) && !added_header {
            if !out.last().is_some_and(|line| line.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(format!("[{section}]"));
            added_header = true;
        }
        if !out.last().is_some_and(|line| line.trim().starts_with('#')) {
            out.push(comment_for(comments, key, name).to_owned());
        }
        out.push(format!("{name} = {value}"));
        seen.insert((*key).to_owned());
    }
}

fn flush_at_end(
    out: &mut Vec<String>,
    section: &str,
    updates: &[(&str, String)],
    comments: &BTreeMap<&str, &str>,
    seen: &BTreeSet<String>,
) {
    for (key, value) in updates {
        let (key_section, name) = match key.rsplit_once('.') {
            Some((head, tail)) => (head, tail),
            None => ("", *key),
        };
        if key_section != section || seen.contains(*key) {
            continue;
        }
        if out.is_empty() && !section.is_empty() {
            out.push(format!("[{section}]"));
        }
        out.push(comment_for(comments, key, name).to_owned());
        out.push(format!("{name} = {value}"));
    }
}

fn comment_for<'a>(comments: &'a BTreeMap<&str, &str>, key: &str, name: &str) -> &'a str {
    comments
        .get(key)
        .or_else(|| comments.get(name))
        .copied()
        .unwrap_or_else(|| match key.split_once('.') {
            Some((section, _)) => comments.get(section).copied().unwrap_or("# Option."),
            None => "# Option.",
        })
}

pub(super) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = dir.join(format!(
        ".{}-{}-{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
