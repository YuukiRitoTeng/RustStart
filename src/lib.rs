pub mod openshell;
pub mod trigger;

use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { App, Setting, File }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub target: String,
    pub kind: Kind,
    pub icon: Option<PathBuf>,
}
impl Entry {
    pub fn new(name: impl Into<String>, target: impl Into<String>, kind: Kind) -> Self {
        Self { name: name.into(), target: target.into(), kind, icon: None }
    }
}

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub pinned: Vec<String>,
    pub recent: Vec<String>,
    pub initialized: bool,
}
impl Preferences {
    pub fn toggle_pin(&mut self, target: &str) {
        if let Some(i) = self.pinned.iter().position(|id| id == target) { self.pinned.remove(i); }
        else { self.pinned.push(target.to_owned()); }
    }
    pub fn move_pin(&mut self, target: &str, delta: isize) {
        if let Some(i) = self.pinned.iter().position(|id| id == target) {
            let j = i.saturating_add_signed(delta).min(self.pinned.len() - 1);
            self.pinned.swap(i, j);
        }
    }
    pub fn record_launch(&mut self, target: &str) {
        self.recent.retain(|id| id != target);
        self.recent.insert(0, target.to_owned());
        self.recent.truncate(30);
    }
    pub fn seed(&mut self, apps: &[Entry]) {
        if self.initialized { return; }
        self.pinned = apps.iter().filter(|a| a.kind == Kind::App).take(12).map(|a| a.target.clone()).collect();
        self.initialized = true;
    }
    pub fn resolve<'a>(&self, ids: &[String], entries: &'a [Entry]) -> Vec<&'a Entry> {
        ids.iter().filter_map(|id| entries.iter().find(|e| &e.target == id)).collect()
    }
}

pub fn config_dir() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA unavailable"))?;
    Ok(PathBuf::from(base).join("RustStart"))
}
pub fn load_preferences() -> io::Result<Preferences> {
    let path = config_dir()?.join("preferences.json");
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(e) => Err(e),
    }
}
pub fn save_preferences(prefs: &Preferences) -> io::Result<()> {
    let dir = config_dir()?;
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("preferences.tmp");
    let bytes = serde_json::to_vec_pretty(prefs).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, dir.join("preferences.json"))
}

pub fn sort_entries(entries: &mut Vec<Entry>) {
    entries.sort_by_key(|entry| (entry.name.to_lowercase(), entry.target.to_lowercase()));
    let mut seen = HashSet::new();
    entries.retain(|entry| seen.insert(entry.target.to_lowercase()));
}

pub fn search<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() { return entries.iter().collect(); }
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut hits: Vec<_> = entries.iter().filter_map(|e| {
        let name = e.name.to_lowercase();
        if !terms.iter().all(|term| name.contains(term)) { return None; }
        let score = if name == query { 0 } else if name.starts_with(&query) { 1 } else { 2 };
        Some((score, e))
    }).collect();
    hits.sort_by_key(|(score, e)| (*score, e.kind != Kind::App, e.name.to_lowercase()));
    hits.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_then_prefix_and_unicode() {
        let entries = vec![Entry::new("Visual Studio Code", "1", Kind::App), Entry::new("Code", "2", Kind::App), Entry::new("代码编辑器", "3", Kind::App), Entry::new("Code Settings", "4", Kind::Setting)];
        assert_eq!(search(&entries, "CODE").iter().map(|e| e.target.as_str()).collect::<Vec<_>>(), ["2", "4", "1"]);
        assert_eq!(search(&entries, "代码")[0].target, "3");
        assert_eq!(search(&entries, "visual code")[0].target, "1");
    }
    #[test] fn pin_order_and_empty_pins_survive() {
        let apps = vec![Entry::new("A", "a", Kind::App), Entry::new("B", "b", Kind::App)];
        let mut p = Preferences::default(); p.seed(&apps); p.move_pin("a", 1);
        assert_eq!(p.pinned, ["b", "a"]); p.toggle_pin("a"); p.toggle_pin("b"); p.seed(&apps);
        assert!(p.pinned.is_empty());
    }
    #[test] fn recents_unique_and_bounded() {
        let mut p = Preferences::default(); for n in 0..40 { p.record_launch(&n.to_string()); } p.record_launch("25");
        assert_eq!(p.recent[0], "25"); assert_eq!(p.recent.len(), 30); assert_eq!(p.recent.iter().filter(|s| *s == "25").count(), 1);
    }
    #[test] fn identities_deduplicate_case_insensitively() {
        let mut entries = vec![Entry::new("App", "A", Kind::App), Entry::new("App", "a", Kind::App)];
        sort_entries(&mut entries); assert_eq!(entries.len(), 1);
    }
}
