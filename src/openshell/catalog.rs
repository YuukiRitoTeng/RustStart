//! Parsed inventory from Open-Shell SettingsUI.cpp and CustomMenu.cpp.
//! Entries retain source symbols so nothing silently disappears during migration.
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SettingDeclaration {
    pub group: String,
    pub name: String,
    pub kind: String,
    pub parent: Option<String>,
    pub declaration: String,
}
impl SettingDeclaration {
    /// These definitions remain in the inventory, but taskbar/start-button
    /// replacement and painting are explicitly out of scope for RustStart.
    pub fn taskbar_visual(&self) -> bool {
        self.group == "Taskbar" || self.group == "StartButton"
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct StandardCommand {
    pub command: String,
    pub id: String,
    pub executable: bool,
    pub folders: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct StandardCommand7 {
    pub command: String,
    pub name_id: String,
    pub label: Option<String>,
    pub tip: Option<String>,
    pub icon: Option<String>,
    pub folder: Option<String>,
    pub link: Option<String>,
    pub flags: Option<String>,
    pub settings: Option<String>,
}

pub fn settings() -> &'static [SettingDeclaration] {
    static DATA: OnceLock<Vec<SettingDeclaration>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../../reference/open-shell/settings.json")).expect("bundled Open-Shell settings declarations"))
}
/// Localized UI may override the source English resource label.
pub fn setting_label(setting:&SettingDeclaration)->String{
    static LABELS:OnceLock<std::collections::HashMap<String,String>>=OnceLock::new();
    let labels=LABELS.get_or_init(||serde_json::from_str(include_str!("../../reference/open-shell/setting-labels.json")).expect("bundled source string table"));
    setting.declaration.split(',').next().and_then(|s|labels.get(s.trim())).cloned().unwrap_or_else(||setting.name.clone())
}
/// Future taskbar integration boundary: retain the upstream declarations
/// without exposing a setter or activating any taskbar behavior.
pub fn taskbar_declarations()->impl Iterator<Item=&'static SettingDeclaration>{
    settings().iter().filter(|s|s.taskbar_visual())
}
pub fn standard_commands() -> &'static [StandardCommand] {
    static DATA: OnceLock<Vec<StandardCommand>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../../reference/open-shell/commands.json")).expect("bundled standard command table"))
}
pub fn standard_commands7() -> &'static [StandardCommand7] {
    static DATA: OnceLock<Vec<StandardCommand7>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../../reference/open-shell/command7.json")).expect("bundled Windows 7 command table"))
}
pub fn standard(command: &str) -> Option<&'static StandardCommand> {
    standard_commands().iter().find(|row| row.command.eq_ignore_ascii_case(command))
}
pub fn standard7(command: &str) -> Option<&'static StandardCommand7> {
    standard_commands7().iter().find(|row| row.command.eq_ignore_ascii_case(command))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_tables_complete() {
        assert_eq!(settings().len(), 369);
        assert_eq!(standard_commands().len(), 58);
        assert_eq!(standard_commands7().len(), 35);
        assert!(settings().iter().any(|s| s.name == "MenuItems7"));
        assert!(taskbar_declarations().any(|s|s.name=="TaskbarOpacity"));
        assert_eq!(standard("PROGRAMS").unwrap().folders, ["FOLDERID_Programs","FOLDERID_CommonPrograms"]);
        assert_eq!(standard7("pc_settings").unwrap().flags.as_deref(), Some("CStdCommand7::ITEM_SINGLE"));
    }
}
