//! Per-user, out-of-process equivalents of the Open-Shell StartMenuExt and
//! StartMenu startup entries. Never a shell replacement registration or DLL
//! loaded into Explorer; the user explicitly enables each integration.
use crate::shell_port::{self,wide};
use ruststart::openshell::runtime_settings;
use std::path::Path;
use windows::{core::PCWSTR,Win32::{Foundation::{ERROR_FILE_NOT_FOUND,ERROR_PATH_NOT_FOUND,WIN32_ERROR},System::Registry::*,UI::WindowsAndMessaging::{MessageBoxW,MB_OK,MB_ICONERROR}}};

const RUN_KEY:&str=r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE:&str="RustStart.OpenShellPort";
const VERBS:[&str;2]=[r"Software\Classes\*\shell\RustStart.Pin",r"Software\Classes\Directory\shell\RustStart.Pin"];
struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){let _=unsafe{RegCloseKey(self.0)};}}
fn status(code:WIN32_ERROR)->Result<(),String>{code.ok().map_err(|e|e.to_string())}
fn missing(code:WIN32_ERROR)->bool{code==ERROR_FILE_NOT_FOUND||code==ERROR_PATH_NOT_FOUND}
fn read(key:&str,name:&str)->Result<Option<String>,String>{
    let key=wide(key);let name=wide(name);let mut size=0u32;
    let flags=RRF_RT_REG_SZ;
    let code=unsafe{RegGetValueW(HKEY_CURRENT_USER,PCWSTR(key.as_ptr()),PCWSTR(name.as_ptr()),flags,None,None,Some(&mut size))};
    if missing(code){return Ok(None);}
    status(code)?;
    if size>65536||size%2!=0{return Err("注册表值格式不适用".into());}
    let mut data=vec![0u16;size as usize/2+1];
    status(unsafe{RegGetValueW(HKEY_CURRENT_USER,PCWSTR(key.as_ptr()),PCWSTR(name.as_ptr()),flags,None,Some(data.as_mut_ptr().cast()),Some(&mut size))})?;
    let n=data.iter().position(|v|*v==0).unwrap_or(data.len());
    Ok(Some(String::from_utf16_lossy(&data[..n])))
}
fn create(key:&str)->Result<Key,String>{
    let mut handle=HKEY::default();let key=wide(key);
    status(unsafe{RegCreateKeyExW(HKEY_CURRENT_USER,PCWSTR(key.as_ptr()),None,PCWSTR::null(),REG_OPTION_NON_VOLATILE,KEY_SET_VALUE,None,&mut handle,None)})?;
    Ok(Key(handle))
}
fn write(key:&str,name:&str,value:&str)->Result<(),String>{
    let handle=create(key)?;let name=wide(name);
    let data=wide(value).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    status(unsafe{RegSetValueExW(handle.0,PCWSTR(name.as_ptr()),None,REG_SZ,Some(&data))})
}
fn command(suffix:&str)->Result<String,String>{
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let exe=exe.to_str().ok_or("程序路径包含无法表示的字符")?;
    // Windows executable paths cannot contain a quote. Never pass through a shell.
    if exe.contains('"'){return Err("无效程序路径".into());}
    Ok(format!("\"{exe}\" {suffix}"))
}
fn assert_owned(value:Option<&str>,expected:&str)->Result<(),String>{
    if value.is_some_and(|value|!value.eq_ignore_ascii_case(expected)){
        Err("已有不同程序路径的注册项，未覆盖或删除".into())
    }else{Ok(())}
}
pub fn autostart_enabled()->Result<bool,String>{
    Ok(read(RUN_KEY,RUN_VALUE)?.is_some_and(|s|command("--startup").is_ok_and(|c|s.eq_ignore_ascii_case(&c))))
}
pub fn autostart(enable:bool)->Result<(),String>{
    if enable{
        let settings=runtime_settings::load().map_err(|e|e.to_string())?;
        if settings.locked("AutoStart")&&!settings.boolean("AutoStart",true){return Err("组策略禁止登录自启".into());}
    }
    let expected=command("--startup")?;let old=read(RUN_KEY,RUN_VALUE)?;
    assert_owned(old.as_deref(),&expected)?;
    if enable{return write(RUN_KEY,RUN_VALUE,&expected);}
    if old.is_some(){
        let handle=create(RUN_KEY)?;let name=wide(RUN_VALUE);
        status(unsafe{RegDeleteValueW(handle.0,PCWSTR(name.as_ptr()))})?;
    }
    Ok(())
}
pub fn pin_menu_enabled()->Result<bool,String>{
    let expected=command("--pin-file \"%1\"")?;
    for base in VERBS{if !read(&format!("{base}\\command"),"")?.is_some_and(|s|s.eq_ignore_ascii_case(&expected)){return Ok(false);}}
    Ok(true)
}
pub fn pin_menu(enable:bool)->Result<(),String>{
    if enable{
        let settings=runtime_settings::load().map_err(|e|e.to_string())?;
        if settings.locked("DisablePinExt")&&settings.boolean("DisablePinExt",false){return Err("组策略禁用资源管理器固定入口".into());}
    }
    let expected=command("--pin-file \"%1\"")?;
    // Validate both registrations before changing either one.
    let mut registered=Vec::new();
    for base in VERBS{
        let old=read(&format!("{base}\\command"),"")?;
        assert_owned(old.as_deref(),&expected)?;
        if old.is_none()&&read(base,"")?.is_some(){return Err("发现非本程序建立的菜单项，未更改".into());}
        registered.push((base,old.is_some()));
    }
    for (base,exists) in registered {
        if enable{
            write(&format!("{base}\\command"),"",&expected)?;
            write(base,"","固定到 RustStart 开始菜单")?;
        }else if exists{
            let base=wide(base);
            status(unsafe{RegDeleteTreeW(HKEY_CURRENT_USER,PCWSTR(base.as_ptr()))})?;
        }
    }
    Ok(())
}
pub fn pin_file(path:&Path)->Result<(),String>{
    let settings=runtime_settings::load().map_err(|e|e.to_string())?;
    if settings.boolean("DisablePinExt",false){return Err("开始菜单设置已禁用资源管理器固定入口".into());}
    shell_port::pin_path(path,&settings)
}
pub fn report(error:&str){
    let error=wide(error);let title=wide("RustStart");
    unsafe{MessageBoxW(None,PCWSTR(error.as_ptr()),PCWSTR(title.as_ptr()),MB_OK|MB_ICONERROR); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn registration_never_overwrites_another_executable(){
        assert!(assert_owned(None,"a").is_ok());
        assert!(assert_owned(Some("A"),"a").is_ok());
        assert!(assert_owned(Some("different"),"a").is_err());
    }
}
