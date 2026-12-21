//! Typed settings/storage derived from Open-Shell's g_Settings. Unknown and
//! unsupported values survive round-trips. No taskbar setting is applied.
use super::{catalog::{self,SettingDeclaration},custom_menu::{self,MenuItem,MenuLayout,MenuOptions,MenuStyle},menu_history::{PinnedMode,RecentHistory}};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,fs,io,path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue { Bool(bool), Int(i64), Text(String) }

#[derive(Clone, Debug)]
pub enum PolicyValue { LockedDefault, LockedValue(SettingValue), Default(SettingValue) }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub overrides: BTreeMap<String,SettingValue>,
    pub recent: RecentHistory,
    /// Local MFU suppression timestamps; never delete Windows UserAssist data.
    pub frequent_cleared_at:u64,
    /// Opt-in diagnostic category mask, independent of Open-Shell registry.
    pub log_categories:u32,
    pub frequent_hidden:BTreeMap<String,u64>,
    /// Original hash-based order lists, keyed by folder identity.
    pub order: BTreeMap<String,Vec<u32>>,
    /// In-memory custom-menu translation lookup.
    #[serde(skip)] pub translations:super::translations::Translations,
    /// Live, read-only Open-Shell policy constraints are never saved to user JSON.
    #[serde(skip)] pub policy: BTreeMap<String,PolicyValue>,
}

/// SettingsUI.cpp links the Win7 and classic controls to a single value.
const LINKS:[(&str,&str);4]=[("MaxRecentDocuments2","MaxRecentDocuments"),("SortRecentDocuments2","SortRecentDocuments"),("ControlPanelCategories2","ControlPanelCategories"),("ConfirmLogOff2","ConfirmLogOff")];
pub fn canonical_setting(name:&str)->&str{
    LINKS.iter().find(|(alias,_)|alias.eq_ignore_ascii_case(name)).map(|(_,master)|*master).unwrap_or(name)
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
        let s=declaration(canonical_setting(name))?;
        if !s.taskbar_visual() {
            match self.policy.get(&s.name){
                Some(PolicyValue::LockedValue(v))=>return Some(v.clone()),
                Some(PolicyValue::LockedDefault)=>{},
                policy=>{
                    if let Some(value)=self.overrides.get(&s.name){return Some(value.clone());}
                    if let Some(PolicyValue::Default(v))=policy{return Some(v.clone());}
                }
            }
        }
        // Open-Shell's UpdateDefaults applies layout-specific values.
        match s.name.as_str() {
            "PinnedPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Win7 {1}else{0})),
            // Default isolation from an installed Open-Shell instance.
            "PinnedItemsPath"=>Some(SettingValue::Text(r"%LOCALAPPDATA%\RustStart\Pinned".into())),
            "RecentPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1 {1}else{2})),
            "MaxRecentPrograms"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1 {5}else{10})),
            "RecentProgsTop"=>Some(SettingValue::Bool(self.style()==MenuStyle::Classic1)),
            "SearchBox"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1{2}else{1})),
            "RecentProgKeys"=>Some(SettingValue::Int(if self.style()==MenuStyle::Classic1{2}else{3})),
            "SkinC1"|"SkinC2"|"SkinW7"=>Some(SettingValue::Text("Immersive".into())),
            "SkinOptionsC1"=>Some(SettingValue::Text("CAPTION=1\nUSER_IMAGE=0\nUSER_NAME=0\nCENTER_NAME=0\nSMALL_ICONS=0\nLARGE_FONT=0\nICON_FRAMES=1\nOPAQUE=0\n".into())),
            "SkinOptionsC2"=>Some(SettingValue::Text("NO_ICONS=1\nUSER_IMAGE=1\nCENTER_NAME=0\nSMALL_ICONS=0\nLARGE_FONT=0\nICON_FRAMES=1\nOPAQUE=0\n".into())),
            "SkinOptionsW7"=>Some(SettingValue::Text("USER_IMAGE=1\nSMALL_ICONS=0\nLARGE_FONT=0\nICON_FRAMES=1\nOPAQUE=0\n".into())),
            "GlassOpacity"=>Some(SettingValue::Int(50)),
            "MenuItems1"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Classic1,true).into())),
            "MenuItems2"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Classic2,true).into())),
            "MenuItems7"=>Some(SettingValue::Text(custom_menu::default_menu(MenuStyle::Win7,true).into())),
            _=>scalar_default(s),
        }
    }
    pub fn refresh_translations(&mut self)->io::Result<()>{
        self.translations=super::translations::Translations::load(&crate::config_dir()?,&self.text("Language").unwrap_or_default())?;
        Ok(())
    }
    pub fn item_label(&self,item:&MenuItem)->String{
        if let Some(key)=item.label.as_deref().and_then(|s|s.strip_prefix('$')){
            if let Some(label)=self.translations.find(key){return label.to_owned();}
        }
        let fallback=super::commands::item_label(item);
        if item.label.as_deref().is_some_and(|s|!s.starts_with('$')){fallback}else{self.ui_text(&fallback)}
    }
    /// Fixed GPUI interface labels use data-only translations too. The
    /// Chinese source label is a stable fallback; dynamic Shell names and
    /// paths are not passed through this lookup.
    pub fn ui_text(&self,label:&str)->String{
        let key=format!("Ui.{label}");
        if let Some(value)=self.translations.find(&key){return value.to_owned();}
        if self.text("Language").is_some_and(|language|language.to_ascii_lowercase().starts_with("en")){
            if let Some(value)=super::translations::english_ui(label){return value.to_owned();}
        }
        label.to_owned()
    }
    pub fn rtl(&self)->bool{self.text("Language").is_some_and(|tag|super::translations::rtl_language(&tag))}
    pub fn boolean(&self,name:&str, fallback:bool)->bool {match self.value(name){Some(SettingValue::Bool(v))=>v,_=>fallback}}
    pub fn integer(&self,name:&str,fallback:i64)->i64 {match self.value(name){Some(SettingValue::Int(v))=>v,_=>fallback}}
    pub fn text(&self,name:&str)->Option<String> {match self.value(name){Some(SettingValue::Text(v))=>Some(v),_=>None}}
    pub fn set(&mut self,name:&str,value:SettingValue)->Result<(),String> {
        let s=declaration(canonical_setting(name)).ok_or_else(||format!("Unknown setting {name}"))?;
        if s.taskbar_visual() {return Err("任务栏及开始按钮外观设置不应用".into());}
        if self.locked(&s.name){return Err("此设置由 Windows 组策略锁定".into());}
        let correct=match s.kind.as_str() {
            "BOOL"=>matches!(value,SettingValue::Bool(_)),
            "INT"|"COLOR"|"HOTKEY"|"HOTKEY_ANY"=>matches!(value,SettingValue::Int(_)),
            _=>matches!(value,SettingValue::Text(_)),
        };
        if !correct {return Err(format!("设置 {} 类型不匹配",s.name));}
        for (alias,master) in LINKS{if master==s.name{self.overrides.remove(alias);}}
        self.overrides.insert(s.name.clone(),value); Ok(())
    }
    pub fn reset(&mut self,name:&str) {if let Some(s)=declaration(canonical_setting(name)){if !self.locked(&s.name){self.overrides.remove(&s.name);for (alias,master) in LINKS{if master==s.name{self.overrides.remove(alias);}}}}}
    pub fn frequent_visible(&self,identity:&str,last_used:u64)->bool{
        last_used>self.frequent_cleared_at&&self.frequent_hidden.get(identity).is_none_or(|t|last_used>*t)
    }
    pub fn locked(&self,name:&str)->bool{declaration(canonical_setting(name)).is_some_and(|s|matches!(self.policy.get(&s.name),Some(PolicyValue::LockedDefault|PolicyValue::LockedValue(_))))}
    pub fn enabled(&self,name:&str)->bool{self.enabled_depth(name,0)}
    fn enabled_depth(&self,name:&str,depth:usize)->bool{
        if depth>=32||self.locked(name){return false;}
        let Some(s)=declaration(name)else{return true;};
        let params=fields(&s.declaration);
        let Some(depend)=params.get(4).and_then(|s|s.strip_prefix("L\"")).and_then(|s|s.strip_suffix('"'))else{return true;};
        let recursive=depend.starts_with('#');
        let expr=depend.trim_start_matches('#');
        let (master,op,val)=['=','~','<','>'].into_iter().find_map(|op|expr.split_once(op).map(|(n,v)|(n,op,v.parse::<i64>().unwrap_or(0)))).unwrap_or((expr,'~',0));
        let Some(parent)=declaration(master)else{return true;};
        let flags=&parent.declaration;
        let classic_both=flags.contains("FLAG_MENU_CLASSIC_BOTH");
        let visible=if classic_both{self.style()!=MenuStyle::Win7}else if flags.contains("FLAG_MENU_CLASSIC1"){self.style()==MenuStyle::Classic1}else if flags.contains("FLAG_MENU_CLASSIC2"){self.style()==MenuStyle::Classic2}else if flags.contains("FLAG_MENU_WIN7"){self.style()==MenuStyle::Win7}else{true};
        if !visible{return true;}
        if recursive&&!self.enabled_depth(master,depth+1){return false;}
        let number=match self.value(master){
            Some(SettingValue::Bool(v))=>i64::from(v),Some(SettingValue::Int(v))=>v,
            Some(SettingValue::Text(v))=>return op!='~'||!v.is_empty(),None=>return true,
        };
        match op{'='=>number==val,'~'=>number!=val,'<'=>number<val,'>'=>number>val,_=>true}
    }
    pub fn style(&self)->MenuStyle {
        // Avoid recursive style-dependent defaults.
        let value=match self.policy.get("MenuStyle"){
            Some(PolicyValue::LockedValue(v))=>Some(v),
            Some(PolicyValue::LockedDefault)=>None,
            Some(PolicyValue::Default(v))=>self.overrides.get("MenuStyle").or(Some(v)),
            None=>self.overrides.get("MenuStyle"),
        };
        match value {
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
            if cmd=="shutdown_box"&&style==MenuStyle::Win7{
                let names=super::settings_text::tokens(&self.text("ShutdownW7").unwrap_or_default()," \t;,");
                if !names.is_empty(){
                    item.children.retain(|entry|{
                        if entry.kind!=custom_menu::ItemKind::Command{return true;}
                        let command=entry.command.as_deref().unwrap_or("");
                        let command=command.strip_suffix("_noupdate").unwrap_or(command);
                        names.iter().any(|name|name.eq_ignore_ascii_case(command))
                    });
                }
            }
            self.apply_menu_settings(&mut item.children,style);
            true
        });
    }
}

pub fn settings_path()->io::Result<PathBuf> {Ok(crate::config_dir()?.join("open-shell-settings.json"))}
pub fn load()->io::Result<RuntimeSettings> {
    let mut settings:RuntimeSettings=match fs::read(settings_path()?) {
        Ok(bytes)=>serde_json::from_slice(&bytes).map_err(io::Error::other)?,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>RuntimeSettings::default(),
        Err(e)=>return Err(e),
    };
    for (alias,master) in LINKS{if let Some(value)=settings.overrides.remove(alias){settings.overrides.entry(master.into()).or_insert(value);}}
    #[cfg(windows)]{
        settings.policy=super::registry_policy::read();
        for (alias,master) in LINKS{
            if let Some(value)=settings.policy.remove(alias){
                let locked=matches!(&value,PolicyValue::LockedValue(_)|PolicyValue::LockedDefault);
                if !settings.policy.contains_key(master)||locked&&matches!(settings.policy.get(master),Some(PolicyValue::Default(_))){
                    settings.policy.insert(master.into(),value);
                }
            }
        }
        return Ok(settings);
    }
    #[cfg(not(windows))]
    Ok(settings)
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
    #[test] fn power_submenu_whitelist_includes_no_update_variants(){
        let mut settings=RuntimeSettings::default();
        settings.set("ShutdownW7",SettingValue::Text("restart, lock".into())).unwrap();
        let menu=settings.menu();
        let power=menu.items.iter().find(|item|item.is_command("shutdown_box")).unwrap();
        let commands=power.children.iter().filter_map(|item|item.command.as_deref()).collect::<Vec<_>>();
        assert_eq!(commands,["lock","restart_noupdate","restart"]);
    }
    #[test] fn linked_classic_and_win7_values_are_one_setting(){
        let mut s=RuntimeSettings::default();
        s.set("MaxRecentDocuments2",SettingValue::Int(8)).unwrap();
        assert_eq!(s.integer("MaxRecentDocuments",0),8);
        s.set("MaxRecentDocuments",SettingValue::Int(12)).unwrap();
        assert_eq!(s.integer("MaxRecentDocuments2",0),12);
        s.policy.insert("MaxRecentDocuments".into(),PolicyValue::LockedValue(SettingValue::Int(4)));
        assert!(s.set("MaxRecentDocuments2",SettingValue::Int(20)).is_err());
        assert_eq!(s.integer("MaxRecentDocuments2",0),4);
    }
    #[test] fn local_mfu_removal_allows_future_use(){
        let mut s=RuntimeSettings::default();
        s.frequent_hidden.insert("APP:x".into(),100);
        assert!(!s.frequent_visible("APP:x",100));
        assert!(s.frequent_visible("APP:x",101));
        s.frequent_cleared_at=200;
        assert!(!s.frequent_visible("APP:y",199));
        assert!(s.frequent_visible("APP:y",201));
    }
    #[test] fn dependency_and_policy_resolution(){
        let mut s=RuntimeSettings::default();
        assert_eq!(s.integer("SearchBox",0),1);
        s.set("SearchBox",SettingValue::Int(0)).unwrap();
        assert!(!s.enabled("SearchFiles"));
        assert!(!s.enabled("SearchContents"));
        s.policy.insert("SearchBox".into(),PolicyValue::LockedValue(SettingValue::Int(1)));
        assert_eq!(s.integer("SearchBox",0),1);
        assert!(s.set("SearchBox",SettingValue::Int(0)).is_err());
        s.policy.insert("SearchFiles".into(),PolicyValue::Default(SettingValue::Bool(false)));
        assert!(!s.enabled("SearchContents"));
        s.policy.insert("SearchFiles".into(),PolicyValue::LockedDefault);
        assert!(s.boolean("SearchFiles",false));
        assert!(!s.enabled("SearchFiles"));
    }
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
