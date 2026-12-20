//! Read the source project's policy precedence (Settings.cpp::LoadValue).
//! RustStart has separate per-user configuration and never writes these keys.
use super::{catalog::{self,SettingDeclaration},runtime_settings::{SettingValue,PolicyValue,RuntimeSettings},menu_history::{RecentHistory,MRU_PROGRAMS_COUNT}};
use std::collections::BTreeMap;
use windows::{core::PCWSTR,Win32::System::Registry::*};

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn dword(root:HKEY,path:&str,name:&str)->Option<u32>{
    let mut value=0u32;let mut size=4u32;
    unsafe{RegGetValueW(root,PCWSTR(wide(path).as_ptr()),PCWSTR(wide(name).as_ptr()),RRF_RT_REG_DWORD|RRF_SUBKEY_WOW6464KEY,None,Some((&mut value as *mut u32).cast()),Some(&mut size))}.ok().ok()?;
    (size==4).then_some(value)
}
fn string(root:HKEY,path:&str,name:&str,multi:bool)->Option<String>{
    let path=wide(path);let name=wide(name);let mut size=0u32;
    let flags=(if multi{RRF_RT_REG_MULTI_SZ}else{RRF_RT_REG_SZ})|RRF_SUBKEY_WOW6464KEY;
    unsafe{RegGetValueW(root,PCWSTR(path.as_ptr()),PCWSTR(name.as_ptr()),flags,None,None,Some(&mut size))}.ok().ok()?;
    if size>2_000_000||size%2!=0{return None;}
    let mut data=vec![0u16;size as usize/2+1];
    unsafe{RegGetValueW(root,PCWSTR(path.as_ptr()),PCWSTR(name.as_ptr()),flags,None,Some(data.as_mut_ptr().cast()),Some(&mut size))}.ok().ok()?;
    let data=String::from_utf16_lossy(&data[..size as usize/2]);
    Some(if multi{data.trim_end_matches('\0').replace('\0',"\n")}else{data.trim_end_matches('\0').to_owned()})
}
fn read_value(root:HKEY,path:&str,name:&str,s:&SettingDeclaration)->Option<SettingValue>{
    match s.kind.as_str(){
        "BOOL"=>dword(root,path,name).map(|v|SettingValue::Bool(v!=0)),
        "INT"|"HOTKEY"|"HOTKEY_ANY"|"COLOR"=>{
            if s.kind=="INT"{
                let radios=catalog::settings().iter().filter(|r|r.kind=="RADIO"&&r.parent.as_deref()==Some(s.name.as_str())).collect::<Vec<_>>();
                if !radios.is_empty(){
                    if let Some(text)=string(root,path,name,false){if let Some(i)=radios.iter().position(|r|r.name.eq_ignore_ascii_case(&text)){return Some(SettingValue::Int(i as i64));}}
                }
            }
            dword(root,path,name).map(|v|SettingValue::Int(i64::from(v as i32)))
        }
        "GROUP"|"RADIO"|"IMAGE"=>None,
        _=>string(root,path,name,s.kind=="MULTISTRING").map(SettingValue::Text),
    }
}
fn group_policy(root:HKEY,path:&str,s:&SettingDeclaration)->Option<PolicyValue>{
    let state=dword(root,path,&format!("{}_State",s.name))?;
    let value=read_value(root,path,&s.name,s)?;
    match state{0=>Some(PolicyValue::LockedValue(value)),1=>Some(PolicyValue::LockedDefault),2=>Some(PolicyValue::Default(value)),_=>None}
}
pub fn read()->BTreeMap<String,PolicyValue>{
    let mut out=BTreeMap::new();
    for s in catalog::settings().iter().filter(|s|!s.taskbar_visual()&&!matches!(s.kind.as_str(),"GROUP"|"RADIO"|"IMAGE")){
        let shared=s.declaration.contains("FLAG_SHARED");
        let component=if shared{"OpenShell"}else{"StartMenu"};
        let policy=format!("Software\\Policies\\OpenShell\\{component}");
        let registry=format!("Software\\OpenShell\\{component}");
        if let Some(value)=group_policy(HKEY_LOCAL_MACHINE,&policy,s){
            let locked=!matches!(value,PolicyValue::Default(_));out.insert(s.name.clone(),value);if locked{continue;}
        }
        if dword(HKEY_LOCAL_MACHINE,&registry,&s.name)==Some(0xDEFA){
            out.insert(s.name.clone(),PolicyValue::LockedDefault);continue;
        }
        if let Some(value)=read_value(HKEY_LOCAL_MACHINE,&registry,&s.name,s){
            out.insert(s.name.clone(),PolicyValue::LockedValue(value));continue;
        }
        if let Some(value)=read_value(HKEY_LOCAL_MACHINE,&registry,&format!("{}_Default",s.name),s){
            out.insert(s.name.clone(),PolicyValue::Default(value));
        }
        if let Some(value)=group_policy(HKEY_CURRENT_USER,&policy,s){out.insert(s.name.clone(),value);}
    }
    out
}

/// Explicit, read-only import of the source project's per-user values.
/// Do not reuse its live pin directory, nor change the original registry.
pub fn import_user(current:&RuntimeSettings)->Result<(RuntimeSettings,usize),String>{
    let mut next=current.clone();let mut imported=0;
    for s in catalog::settings().iter().filter(|s|!s.taskbar_visual()&&!matches!(s.kind.as_str(),"GROUP"|"RADIO"|"IMAGE")&&!s.declaration.contains("FLAG_NOSAVE")){
        if s.name=="PinnedItemsPath"||s.declaration.contains("FLAG_SHARED"){continue;}
        if let Some(value)=read_value(HKEY_CURRENT_USER,r"Software\OpenShell\StartMenu",&s.name,s){
            if next.set(&s.name,value).is_ok(){imported+=1;}
        }
    }
    let mru=RecentHistory::from_storage((0..MRU_PROGRAMS_COUNT).map_while(|i|string(HKEY_CURRENT_USER,r"Software\OpenShell\StartMenu\MRU",&i.to_string(),false)));
    // Preserve existing RustStart history, keeping newly used programs first.
    if imported==0&&mru.identities().is_empty(){return Err("未找到可导入的 Open-Shell 用户设置或最近记录".into());}
    let mut merged=mru;
    for item in current.recent.identities().iter().rev(){merged.record(item);}
    next.recent=merged;
    Ok((next,imported))
}
pub fn source_pin_path()->String{
    string(HKEY_CURRENT_USER,r"Software\OpenShell\StartMenu","PinnedItemsPath",false)
        .filter(|s|!s.trim().is_empty()).unwrap_or_else(||r"%APPDATA%\OpenShell\Pinned".into())
}
