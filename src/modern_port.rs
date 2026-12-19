//! Localized Windows settings search using the same OS manifest as Open-Shell.
//! This is a read-only system catalog, not a fixed list of URI guesses.
use crate::{platform,shell_port::{self,wide}};
use ruststart::openshell::modern_settings::{self,ModernSetting,Activation};
use std::{cell::RefCell,collections::HashMap,fs,path::PathBuf,sync::OnceLock};
use windows::{core::{PCWSTR,PWSTR,w},Win32::{Foundation::{ERROR_INSUFFICIENT_BUFFER,HLOCAL,LocalFree},Storage::Packaging::Appx::GetPackagesByPackageFamily,System::{Com::{CoCreateInstance,CLSCTX_INPROC_SERVER},SystemInformation::GetWindowsDirectoryW,Environment::ExpandEnvironmentStringsW},UI::Shell::{SHLoadIndirectString,IApplicationActivationManager,ApplicationActivationManager,AO_NONE,CommandLineToArgvW}}};

fn windows_dir()->Result<PathBuf,String>{
    let mut buf=vec![0u16;32768];
    let n=unsafe{GetWindowsDirectoryW(Some(&mut buf))}as usize;
    if n==0||n>=buf.len(){return Err("无法定位 Windows 系统目录".into());}
    Ok(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}
fn full_package(family:&str)->Option<String>{
    let family=wide(family);let mut count=0;let mut length=0;
    let code=unsafe{GetPackagesByPackageFamily(PCWSTR(family.as_ptr()),&mut count,None,&mut length,None)};
    if code!=ERROR_INSUFFICIENT_BUFFER||count==0||count>1024||length>1_000_000{return None;}
    let mut names=vec![PWSTR::null();count as usize];let mut buffer=vec![0u16;length as usize];
    unsafe{GetPackagesByPackageFamily(PCWSTR(family.as_ptr()),&mut count,Some(names.as_mut_ptr()),&mut length,Some(PWSTR(buffer.as_mut_ptr())))}.ok().ok()?;
    if count==0||names[0].is_null(){return None;}
    unsafe{names[0].to_string()}.ok()
}
fn indirect(raw:&str)->Option<String>{
    let mut buf=[0u16;2048];
    unsafe{SHLoadIndirectString(PCWSTR(wide(raw).as_ptr()),&mut buf,None)}.ok()?;
    Some(String::from_utf16_lossy(&buf[..buf.iter().position(|v|*v==0).unwrap_or(buf.len())]))
}
fn manifest()->Result<Vec<ModernSetting>,String>{
    let root=windows_dir()?.join("ImmersiveControlPanel").join("Settings");
    let newer=root.join("AllSystemSettings_{FDB289F3-FCFC-4702-8015-18926E996EC1}.xml");
    let path=if newer.exists(){newer}else{root.join("AllSystemSettings_{253E530E-387D-4BC2-959D-E6F86122E5F2}.xml")};
    let bytes=fs::read(&path).map_err(|e|format!("{}: {e}",path.display()))?;
    let text=if let Some(data)=bytes.strip_prefix(&[0xff,0xfe]){
        if data.len()%2!=0{return Err("设置清单 UTF-16 长度无效".into());}
        String::from_utf16(&data.chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]])).collect::<Vec<_>>()).map_err(|e|e.to_string())?
    }else{
        String::from_utf8(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&bytes).to_vec()).map_err(|e|e.to_string())?
    };
    let packages=RefCell::new(HashMap::<String,Option<String>>::new());
    modern_settings::parse_manifest(&text,|value|{
        if let Some(resolved)=indirect(value).filter(|s|!s.is_empty()){return resolved;}
        let Some((family,resource))=value.strip_prefix("@{").and_then(|s|s.strip_suffix('}')).and_then(|s|s.split_once('?'))else{return String::new();};
        let package=packages.borrow_mut().entry(family.into()).or_insert_with(||full_package(family)).clone();
        package.and_then(|p|indirect(&format!("@{{{p}?{resource}}}"))).unwrap_or_default()
    })
}
pub fn discover()->Result<Vec<ModernSetting>,String>{
    // The catalog is process-local, matching the source's in-memory cache.
    // A newly launched instance re-reads the local Windows version/language.
    static CACHE:OnceLock<Result<Vec<ModernSetting>,String>>=OnceLock::new();
    CACHE.get_or_init(manifest).clone()
}
fn legacy(command:&str)->Result<(),String>{
    // Only commands from the Windows-owned XML are eligible. The executable
    // must resolve within Windows; no cmd.exe, PowerShell or user PATH fallback.
    let mut buf=vec![0u16;32768];
    let len=unsafe{ExpandEnvironmentStringsW(PCWSTR(wide(command).as_ptr()),Some(&mut buf))}as usize;
    if len==0||len>buf.len(){return Err("系统设置命令无法展开".into());}
    let mut count=0;
    let args=unsafe{CommandLineToArgvW(PCWSTR(buf.as_ptr()),&mut count)};
    if args.is_null(){return Err("系统设置命令格式无效".into());}
    struct Argv(*mut PWSTR);
    impl Drop for Argv{fn drop(&mut self){unsafe{let _=LocalFree(Some(HLOCAL(self.0.cast())));}}}
    let _owner=Argv(args);
    if count<=0||count>256{return Err("系统设置参数无效".into());}
    let values=unsafe{std::slice::from_raw_parts(args,count as usize)}.iter().map(|v|unsafe{v.to_string()}.map_err(|e|e.to_string())).collect::<Result<Vec<_>,_>>()?;
    let root=windows_dir()?.canonicalize().map_err(|e|e.to_string())?;
    let path=PathBuf::from(&values[0]);
    let path=if path.is_absolute(){path}else{root.join("System32").join(path)};
    let path=path.canonicalize().map_err(|e|e.to_string())?;
    let filename=path.file_name().and_then(|s|s.to_str()).unwrap_or("").to_lowercase();
    if !path.starts_with(&root)||!path.extension().is_some_and(|s|s.eq_ignore_ascii_case("exe"))||matches!(filename.as_str(),"cmd.exe"|"powershell.exe"|"pwsh.exe"|"wscript.exe"|"cscript.exe"){
        return Err("该旧版设置入口不使用受支持的 Windows 系统程序".into());
    }
    std::process::Command::new(path).args(&values[1..]).spawn().map_err(|e|e.to_string())?;Ok(())
}
pub fn open(setting:&ModernSetting)->Result<(),String>{
    if !shell_port::control_panel_allowed(){return Err("Windows 策略禁止访问设置".into());}
    match setting.activation().ok_or("该设置没有有效入口")?{
        Activation::Shell(uri)=>platform::launch(&uri,false),
        Activation::Legacy(command)=>legacy(&command),
        Activation::Page(args)=>{
            let _apartment=shell_port::Apartment::new()?;
            let manager:IApplicationActivationManager=unsafe{CoCreateInstance(&ApplicationActivationManager,None,CLSCTX_INPROC_SERVER)}.map_err(|e|e.to_string())?;
            unsafe{manager.ActivateApplication(w!("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),PCWSTR(wide(&args).as_ptr()),AO_NONE)}.map_err(|e|e.to_string())?;
            Ok(())
        }
    }
}
