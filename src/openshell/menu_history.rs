//! Start menu root selection and MRU behavior from Open-Shell
//! MenuContainer.cpp (ToggleStartMenu, AddMRUShortcut, DeleteMRUShortcut)
//! and StartMenuHelper/StartMenuExt.cpp. No shell/registry writes.
use super::{custom_menu::MenuStyle, settings_text::eq_key};
use serde::{Deserialize,Serialize};
use std::{path::{Path,PathBuf},fs,io};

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

/// Copy original pin shortcut files to the independent RustStart directory.
/// Preserve every existing destination, including same-named user shortcuts.
pub fn copy_pins(source:&Path,destination:&Path)->io::Result<(usize,usize)>{
    let source=source.canonicalize()?;
    fs::create_dir_all(destination)?;
    let destination=destination.canonicalize()?;
    if source==destination{return Err(io::Error::other("源和目标固定目录相同"));}
    let mut copied=0;let mut skipped=0;
    for entry in fs::read_dir(&source)?{
        let entry=entry?;
        if !entry.file_type()?.is_file()||!entry.path().extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")||e.eq_ignore_ascii_case("url")){continue;}
        let target=destination.join(entry.file_name());
        if entry.metadata()?.len()>16*1024*1024{skipped+=1;continue;}
        if fs::symlink_metadata(&target).is_ok(){skipped+=1;continue;}
        match copy_pin_file(&entry.path(),&target){
            Ok(())=>copied+=1,
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>skipped+=1,
            Err(e)=>return Err(e),
        }
    }
    Ok((copied,skipped))
}
#[cfg(windows)]
fn copy_pin_file(source:&Path,target:&Path)->io::Result<()>{
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR,Win32::Storage::FileSystem::CopyFileW};
    let source=source.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let target=target.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    // CopyFile keeps alternate data streams such as Zone.Identifier and
    // guarantees fail-if-exists at the filesystem operation itself.
    unsafe{CopyFileW(PCWSTR(source.as_ptr()),PCWSTR(target.as_ptr()),true)}.map_err(|e|{
        let code=e.code().0 as u32;
        if code&0xffff0000==0x80070000{io::Error::from_raw_os_error((code&0xffff)as i32)}else{io::Error::other(e.to_string())}
    })
}
#[cfg(not(windows))]
fn copy_pin_file(source:&Path,target:&Path)->io::Result<()>{
    let mut input=fs::File::open(source)?;
    let mut output=fs::OpenOptions::new().write(true).create_new(true).open(target)?;
    if let Err(error)=io::copy(&mut input,&mut output).and_then(|_|output.sync_all()){
        drop(output);let _=fs::remove_file(target);return Err(error);
    }
    Ok(())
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
    fn migrate_shortcuts_without_modifying_source_or_overwriting(){
        let root=std::env::temp_dir().join(format!("ruststart-pins-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let source=root.join("old");let dest=root.join("new");
        fs::create_dir_all(&source).unwrap();fs::create_dir_all(&dest).unwrap();
        fs::write(source.join("保留.lnk"),b"old").unwrap();
        fs::write(source.join("new.url"),b"web").unwrap();
        fs::write(source.join("ignored.exe"),b"not a shortcut").unwrap();
        fs::write(dest.join("保留.lnk"),b"current").unwrap();
        assert_eq!(copy_pins(&source,&dest).unwrap(),(1,1));
        assert_eq!(fs::read(dest.join("保留.lnk")).unwrap(),b"current");
        assert_eq!(fs::read(source.join("保留.lnk")).unwrap(),b"old");
        assert!(!dest.join("ignored.exe").exists());
        assert!(copy_pins(&source,&source).is_err());
        fs::remove_dir_all(root).unwrap();
    }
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
