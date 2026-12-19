//! Typed settings/storage derived from Open-Shell's g_Settings. Unknown and
//! unsupported values survive round-trips. No taskbar setting is applied.
use super::{catalog::{self,SettingDeclaration},custom_menu::{self,MenuItem,MenuLayout,MenuOptions,MenuStyle},menu_history::{PinnedMode,RecentHistory}};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,fs,io,path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue { Bool(bool), Int(i64), Text(String) }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub overrides: BTreeMap<String,SettingValue>,
    pub recent: RecentHistory,
    /// Original hash-based order lists, keyed by folder identity.
    pub order: BTreeMap<String,Vec<u32>>,
}

fn declaration(name: &str) -> Option<&'static SettingDeclaration> {
    catalog::settings().iter().find(|s| s.name.eq_ignore_ascii_case(name) && s.kind!="GROUP" && s.kind!="RADIO")
}
/// Split C++ initializer expressions without splitting quoted commas.
fn fields(value:&str)->Vec<&str> {
    let mut out=Vec::new(); let mut start=0; let mut quoted=false; let mut escaped=false;
    for (i,c) in value.char_indices() {
        if quoted && escaped { escaped=false; continue; }
        if quoted && c=='\\' {escaped=true;continue;}
        if c=='"' {quoted=!quoted;}
        if !quoted && c==',' {out.push(value[start..i].trim());start=i+1;}
    }
    out.push(value[start..].trim());out
}
pub fn default_expression(setting:&SettingDeclaration)->Option<&str> { fields(&setting.declaration).get(2).copied() }
fn scalar_default(s:&SettingDeclaration)->Option<SettingValue> {
    let value=default_expression(s)?;
    if s.kind=="BOOL" {return value.parse::<i64>().ok().map(|v|SettingValue::Bool(v!=0));}
    if matches!(s.kind.as_str(),"INT"|"COLOR"|"HOTKEY"|"HOTKEY_ANY") {
        return value.parse::<i64>().ok().or_else(|| value.strip_prefix("0x").and_then(|v|i64::from_str_radix(v,16).ok())).map(SettingValue::Int);
    }
    let raw=value.strip_prefix('L').unwrap_or(value);
    if raw.starts_with('"') {return serde_json::from_str::<String>(raw).ok().map(SettingValue::Text);}
    None
}

impl RuntimeSettings {
    pub fn value(&self,name:&str)->Option<SettingValue> {
        let s=declaration(name)?;
        if !s.taskbar_visual() {
            if let Some(value)=self.overrides.get(&s.name) {return Some(value.clone());}
        }
        // Open-Shell's UpdateDefaults applies layout-specific values.
        match s.name.as_str() {
            "PinnedPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Win7 {1}else{0})),
            "RecentPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1 {1}else{2})),
            "MaxRecentPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1 {5}else{10})),
            "RecentProgsTop"=>Some(SettingValue::Bool(self.style()==MenuStyle::Classic1)),
            "GlassOpacity"=>Some(SettingValue::Int(50)),
            "MenuItems1"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Classic1,true).into())),
            "MenuItems2"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Classic2,true).into())),
            "MenuItems7"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Win7,true).into())),
            _=>scalar_default(s),
        }
    }
    pub fn boolean(&self,name:&str, fallback:bool)->bool {match self.value(name){Some(SettingValue::Bool(v))=>v,_=>fallback}}
    pub fn integer(&self,name:&str,fallback:i64)->i64 {match self.value(name){Some(SettingValue::Int(v))=>v,_=>fallback}}
    pub fn text(&self,name:&str)->Option<String> {match self.value(name){Some(SettingValue::Text(v))=>Some(v),_=>None}}
    pub fn set(&mut self,name:&str,value:SettingValue)->Result<(),String> {
        let s=declaration(name).ok_or_else(||format!("Unknown setting {name}"))?;
        if s.taskbar_visual() {return Err("任务栏及开始按钮外观设置不应用".into());}
        let correct=match s.kind.as_str() {
            "BOOL"=>matches!(value,SettingValue::Bool(_)),
            "INT"|"COLOR"|"HOTKEY"|"HOTKEY_ANY"=>matches!(value,SettingValue::Int(_)),
            _=>matches!(value,SettingValue::Text(_)),
        };
        if !correct {return Err(format!("设置 {} 类型不匹配",s.name));}
        self.overrides.insert(s.name.clone(),value); Ok(())
    }
    pub fn reset(&mut self,name:&str) {if let Some(s)=declaration(name){self.overrides.remove(&s.name);}}
    pub fn style(&self)->MenuStyle {
        // Avoid recursive style-dependent defaults.
        match self.overrides.get("MenuStyle") {
            Some(SettingValue::Int(0))=>MenuStyle::Classic1,Some(SettingValue::Int(1))=>MenuStyle::Classic2,_=>MenuStyle::Win7,
        }
    }
    pub fn pinned_mode(&self)->PinnedMode {
        if self.integer("PinnedPrograms",1)==0 {PinnedMode::FastStartMenu}else{PinnedMode::DedicatedFolder}
    }
    pub fn menu(&self)->MenuLayout {
        let style=self.style();
        let key=match style {MenuStyle::Classic1=>"MenuItems1",MenuStyle::Classic2=>"MenuItems2",MenuStyle::Win7=>"MenuItems7"};
        let options=MenuOptions{modern_os:true,programs_inline:self.integer("ProgramsStyle",1)==1,include_modern_apps:self.boolean("AllProgramsMetro",true),control_panel_categories:self.boolean("ControlPanelCategories",false)};
        let text=self.text(key).unwrap_or_else(||custom_menu::default_menu(style,true).into());
        let mut layout=custom_menu::parse_menu(style,&text,options);
        self.apply_menu_settings(&mut layout.items,style);
        layout
    }
    fn apply_menu_settings(&self,items:&mut Vec<MenuItem>,style:MenuStyle){
        items.retain_mut(|item|{
            let cmd=item.command.as_deref().unwrap_or("");
            if cmd=="programs" && style==MenuStyle::Win7 && self.integer("ProgramsStyle",1)==2 {return false;}
            if cmd=="search_box" && self.integer("SearchBox",1)==0 {return false;}
            if style!=MenuStyle::Win7 {
                // MenuContainer::UpdateStdOptions: classic special item values
                // 0 (hidden), 1 (single item) and 2 (expanded menu).
                let mode=match cmd {
                    "computer"=>Some("Computer"),"favorites"=>Some("Favorites"),"recent_documents"=>Some("Documents"),
                    "user_files"=>Some("UserFiles"),"user_documents"=>Some("UserDocuments"),
                    "user_pictures"=>Some("UserPictures"),"control_panel"=>Some("ControlPanel"),
                    "network"=>Some("Network"),"printers"=>Some("Printers"),"shutdown_box"=>Some("Shutdown"),
                    _=>None,
                };
                if let Some(key)=mode {
                    match self.integer(key,1) {
                        0=>return false,
                        1=>if !item.has_flag("NOEXPAND"){item.flags.push("NOEXPAND".into());},
                        _=>{},
                    }
                }
                let visible=match cmd{
                    "apps"=>Some("ShowAppsMenu"),"help"=>Some("Help"),"run"=>Some("Run"),
                    "search"=>Some("Search"),"logoff"=>Some("LogOff"),"undock"=>Some("Undock"),
                    _=>None,
                };
                if visible.is_some_and(|key|!self.boolean(key,true)){return false;}
            }
            self.apply_menu_settings(&mut item.children,style);
            true
        });
    }
}

pub fn settings_path()->io::Result<PathBuf> {Ok(crate::config_dir()?.join("open-shell-settings.json"))}
pub fn load()->io::Result<RuntimeSettings> {
    match fs::read(settings_path()?) {
        Ok(bytes)=>serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(RuntimeSettings::default()),
        Err(e)=>Err(e),
    }
}
pub fn save(settings:&RuntimeSettings)->io::Result<()> {
    let file=settings_path()?; if let Some(parent)=file.parent(){fs::create_dir_all(parent)?;}
    let tmp=file.with_extension("json.tmp");
    fs::write(&tmp,serde_json::to_vec_pretty(settings).map_err(io::Error::other)?)?;
    fs::rename(tmp,file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn schema_defaults_and_layout_settings() {
        let mut s=RuntimeSettings::default();
        assert_eq!(s.style(),MenuStyle::Win7);
        assert_eq!(s.integer("PinnedPrograms",0),1);
        assert!(s.boolean("EnableContextMenu",false));
        assert!(s.set("MenuStyle",SettingValue::Int(0)).is_ok());
        assert_eq!(s.style(),MenuStyle::Classic1);
        assert_eq!(s.integer("MaxRecentPrograms",0),5);
        assert_eq!(s.pinned_mode(),PinnedMode::FastStartMenu);
        assert_eq!(s.menu().style,MenuStyle::Classic1);
        assert!(s.set("MenuStyle",SettingValue::Text("bad".into())).is_err());
        assert!(s.set("TaskbarOpacity",SettingValue::Int(0)).is_err());
    }
    #[test] fn classic_visibility_and_expansion_match_source(){
        let mut s=RuntimeSettings::default();
        s.set("MenuStyle",SettingValue::Int(0)).unwrap();
        s.set("Favorites",SettingValue::Int(0)).unwrap();
        s.set("Computer",SettingValue::Int(1)).unwrap();
        let layout=s.menu();
        assert!(!layout.items.iter().any(|i|i.is_command("favorites")));
        assert!(layout.items.iter().find(|i|i.is_command("computer")).unwrap().has_flag("NOEXPAND"));
        s.set("Run",SettingValue::Bool(false)).unwrap();
        assert!(!s.menu().items.iter().any(|i|i.is_command("run")));
    }
    #[test] fn unknown_values_round_trip() {
        let data=r#"{"overrides":{"FutureSetting":"keep","SearchFiles":false}}"#;
        let s:RuntimeSettings=serde_json::from_str(data).unwrap();
        assert!(!s.boolean("SearchFiles",true));
        assert_eq!(s.overrides.get("FutureSetting"),Some(&SettingValue::Text("keep".into())));
        assert_eq!(serde_json::from_str::<RuntimeSettings>(&serde_json::to_string(&s).unwrap()).unwrap().overrides,s.overrides);
    }
}
