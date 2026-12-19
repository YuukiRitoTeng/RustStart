//! Load user-installed Open-Shell .skin/.skin7 resources as DATA only.
//! GPUI consumes the supported textual theme values; no DLL code executes.
use crate::shell_port::wide;
use ruststart::openshell::{skin::{self,Theme},runtime_settings::RuntimeSettings,custom_menu::MenuStyle};
use std::{fs,path::{Path,PathBuf}};
use windows::{core::{PCWSTR,w},Win32::{Foundation::{HMODULE,FreeLibrary},Globalization::{MultiByteToWideChar,CP_ACP,MULTI_BYTE_TO_WIDE_CHAR_FLAGS},System::LibraryLoader::*}};
fn decode(bytes:&[u8])->Result<String,String>{
    if let Some(bytes)=bytes.strip_prefix(&[0xff,0xfe]){
        if bytes.len()%2!=0{return Err("皮肤 UTF-16 格式错误".into());}
        return String::from_utf16(&bytes.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect::<Vec<_>>()).map(|s|s.trim_end_matches('\0').to_owned()).map_err(|e|e.to_string());
    }
    let bytes=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes);
    if let Ok(s)=std::str::from_utf8(bytes){return Ok(s.trim_end_matches('\0').to_owned());}
    let flags=MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    let len=unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,None)};
    if len<=0{return Err("无法解码皮肤文本".into());}
    let mut data=vec![0u16;len as usize];
    if unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,Some(&mut data))}<=0{return Err("无法解码皮肤文本".into());}
    Ok(String::from_utf16_lossy(&data).trim_end_matches('\0').to_owned())
}
struct Resource(HMODULE);
impl Drop for Resource{fn drop(&mut self){unsafe{let _=FreeLibrary(self.0);}}}
impl Resource{
    fn load(path:&Path)->Result<Self,String>{
        let path=path.canonicalize().map_err(|e|e.to_string())?;
        let flags=LOAD_LIBRARY_AS_DATAFILE|LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        unsafe{LoadLibraryExW(PCWSTR(wide(&path.to_string_lossy()).as_ptr()),None,flags)}.map(Self).map_err(|e|e.to_string())
    }
    fn text(&self,id:u16)->Result<String,String>{
        let info=unsafe{FindResourceW(Some(self.0),PCWSTR(usize::from(id)as*const u16),w!("SKIN"))};
        if info.0.is_null(){return Err(format!("皮肤资源 {id} 不存在"));}
        let size=unsafe{SizeofResource(Some(self.0),info)}as usize;
        if size==0||size>4*1024*1024{return Err("皮肤资源大小无效".into());}
        let handle=unsafe{LoadResource(Some(self.0),info)}.map_err(|e|e.to_string())?;
        let data=unsafe{LockResource(handle)};
        if data.is_null(){return Err("无法读取皮肤文本".into());}
        decode(unsafe{std::slice::from_raw_parts(data.cast::<u8>(),size)})
    }
}
pub fn keys(style:MenuStyle)->(&'static str,&'static str,&'static str){
    match style{MenuStyle::Classic1=>("SkinC1","SkinVariationC1","SkinOptionsC1"),MenuStyle::Classic2=>("SkinC2","SkinVariationC2","SkinOptionsC2"),MenuStyle::Win7=>("SkinW7","SkinVariationW7","SkinOptionsW7")}
}
pub fn load(settings:&RuntimeSettings)->Result<Theme,String>{
    let (name,variation,options)=keys(settings.style());
    let name=settings.text(name).unwrap_or_default();
    let name=name.trim();
    if name.is_empty(){return Ok(Theme::default());}
    let dir=ruststart::config_dir().map_err(|e|e.to_string())?.join("Skins");
    let variation=settings.text(variation).unwrap_or_default();
    let options=settings.text(options).unwrap_or_default();
    let raw=PathBuf::from(name);
    let path=if raw.is_absolute(){raw}else{
        let path=dir.join(&raw);
        if path.extension().is_some(){path}else{path.with_extension(if settings.style()==MenuStyle::Win7{"skin7"}else{"skin"})}
    };
    // The native Open-Shell built-in binary skins are not bundled. The
    // independent GPUI theme remains usable if users have not installed one.
    if !path.exists()&&name=="Windows Aero"{return Ok(Theme::default());}
    let mut body;
    if path.extension().is_some_and(|s|s.eq_ignore_ascii_case("txt")){
        body=decode(&fs::read(&path).map_err(|e|e.to_string())?)?;
        if let Some(id)=skin::variation_id(&body,&variation).filter(|id|*id>1){
            let file=path.with_file_name(format!("{id}.txt"));
            let extra=decode(&fs::read(file).map_err(|e|e.to_string())?)?;
            body.push('\n');body.push_str(&extra);
        }
    }else{
        if !path.extension().is_some_and(|s|s.eq_ignore_ascii_case("skin")||s.eq_ignore_ascii_case("skin7")){return Err("仅支持 .skin、.skin7 和文本皮肤".into());}
        let resource=Resource::load(&path)?;
        body=resource.text(1)?;
        if let Some(id)=skin::variation_id(&body,&variation).filter(|id|*id>1){
            let extra=resource.text(id)?;body.push('\n');body.push_str(&extra);
        }
    }
    Ok(skin::theme(&body,&options,settings.style()!=MenuStyle::Classic1))
}
