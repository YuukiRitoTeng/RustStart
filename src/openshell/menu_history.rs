//! Start menu root selection and MRU behavior from Open-Shell
//! MenuContainer.cpp (ToggleStartMenu, AddMRUShortcut, DeleteMRUShortcut)
//! and StartMenuHelper/StartMenuExt.cpp. No shell/registry writes.
use super::{custom_menu::MenuStyle, settings_text::eq_key};
use serde::{Deserialize,Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedMode { FastStartMenu, DedicatedFolder }
impl PinnedMode {
    pub fn for_style(style: MenuStyle) -> Self {
        if style == MenuStyle::Win7 { Self::DedicatedFolder } else { Self::FastStartMenu }
    }
}

/// Shell-resolved user & common Start Menu roots; no hardcoded profile path.
/// The default dedicated folder is RustStart's own directory, so the port
/// cannot mutate an existing Open-Shell installation's pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinFolders {
    pub user_start_menu: PathBuf,
    pub common_start_menu: Option<PathBuf>,
    pub dedicated: PathBuf,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuRoots {
    pub primary: PathBuf,
    pub secondary: Option<PathBuf>,
}
impl PinFolders {
    pub fn menu_roots(&self, mode: PinnedMode, all_programs: bool, include_common: bool) -> MenuRoots {
        if all_programs || mode == PinnedMode::FastStartMenu {
            MenuRoots { primary:self.user_start_menu.clone(),secondary:if include_common {self.common_start_menu.clone()} else {None} }
        } else {
            MenuRoots { primary:self.dedicated.clone(),secondary:None }
        }
    }
}

pub const MRU_PROGRAMS_COUNT: usize = 40;
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct RecentHistory(Vec<String>);
impl RecentHistory {
    pub fn from_storage(rows: impl IntoIterator<Item=String>) -> Self {
        // Open-Shell stops at the first empty/missing numbered record.
        Self(rows.into_iter().take_while(|s| !s.is_empty()).take(MRU_PROGRAMS_COUNT).collect())
    }
    pub fn record(&mut self, identity: &str) {
        if identity.is_empty() { return; }
        if let Some(i)=self.0.iter().position(|item| eq_key(item,identity)) {
            let old=self.0.remove(i);
            self.0.insert(0,old);
        } else {
            self.0.insert(0,identity.to_owned());
        }
        self.0.truncate(MRU_PROGRAMS_COUNT);
    }
    pub fn record_appid(&mut self, appid: &str) {
        if !appid.is_empty() { self.record(&format!("APP:{appid}")); }
    }
    pub fn remove(&mut self, identity:&str) { self.0.retain(|item| !eq_key(item,identity)); }
    pub fn clear(&mut self) { self.0.clear(); }
    pub fn identities(&self)->&[String] { &self.0 }
    /// Skip targets that Shell cannot resolve and pinned duplicates, then
    /// apply the configured maximum. Actual Shell resolution stays outside
    /// this module. Frequent mode uses separate Windows UserAssist data.
    pub fn visible<T>(&self, maximum:usize, mut resolve:impl FnMut(&str)->Option<T>)->Vec<T> {
        self.0.iter().filter_map(|id| resolve(id)).take(maximum.min(MRU_PROGRAMS_COUNT)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_pin_selection_never_seeds_alphabetical_apps() {
        let folders=PinFolders{user_start_menu:"user".into(),common_start_menu:Some("common".into()),dedicated:"own-pins".into()};
        assert_eq!(PinnedMode::for_style(MenuStyle::Win7),PinnedMode::DedicatedFolder);
        assert_eq!(PinnedMode::for_style(MenuStyle::Classic1),PinnedMode::FastStartMenu);
        assert_eq!(folders.menu_roots(PinnedMode::DedicatedFolder,false,true),MenuRoots{primary:"own-pins".into(),secondary:None});
        assert_eq!(folders.menu_roots(PinnedMode::DedicatedFolder,true,true),MenuRoots{primary:"user".into(),secondary:Some("common".into())});
        assert!(folders.menu_roots(PinnedMode::FastStartMenu,false,false).secondary.is_none());
    }
    #[test]
    fn bounded_case_insensitive_mru_with_appids() {
        let mut history=RecentHistory::default();
        for i in 0..45 {history.record(&format!("{i}"));}
        history.record("44");
        history.record_appid("Package!App");
        history.record_appid("package!app");
        assert_eq!(history.identities().len(),40);
        assert_eq!(history.identities()[0],"APP:Package!App");
        history.remove("app:package!app");
        assert_eq!(history.identities()[0],"44");
        assert_eq!(history.visible(2,|id| (id!="44").then(|| id.to_string())),["43","42"]);
        history.clear();
        assert!(history.identities().is_empty());
    }
}
