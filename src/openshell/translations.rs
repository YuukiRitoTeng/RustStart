//! Open-Shell Translations.cpp: language-priority lookup and data-only
//! overrides. The existing Chinese UI is the fallback if a string is absent.
use super::settings_text::SettingsText;
use std::{io::{self,Read},path::Path};

#[derive(Clone,Debug,Default)]
pub struct Translations{base:SettingsText,overrides:SettingsText}
impl Translations{
    pub fn from_text(base:&str,overrides:&str,language:&str)->Self{
        let langs=[language,"default","en-US"];
        Self{base:SettingsText::parse(base).filter_languages(&langs),overrides:SettingsText::parse(overrides)}
    }
    pub fn find(&self,key:&str)->Option<&str>{self.overrides.find(key).or_else(||self.base.find(key))}
    pub fn load(directory:&Path,language:&str)->io::Result<Self>{
        let base=read_optional(&directory.join("translations.ini"))?;
        let overrides=read_optional(&directory.join("translation-overrides.ini"))?;
        Ok(Self::from_text(&base,&overrides,if language.is_empty(){"zh-CN"}else{language}))
    }
}
fn read_optional(path:&Path)->io::Result<String>{
    let file=match std::fs::File::open(path){Ok(file)=>file,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(String::new()),Err(e)=>return Err(e)};
    let mut bytes=Vec::new();file.take(2*1024*1024+1).read_to_end(&mut bytes)?;
    if bytes.len()>2*1024*1024{return Err(io::Error::new(io::ErrorKind::InvalidData,"translation exceeds 2 MiB"));}
    if let Some(bytes)=bytes.strip_prefix(&[0xff,0xfe]){
        if bytes.len()%2!=0{return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid UTF-16 translation"));}
        return String::from_utf16(&bytes.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect::<Vec<_>>()).map_err(io::Error::other);
    }
    let bytes=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&bytes);
    if let Ok(text)=std::str::from_utf8(bytes){return Ok(text.to_owned());}
    #[cfg(windows)]{
        use windows::Win32::Globalization::{MultiByteToWideChar,CP_ACP,MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
        let flags=MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
        let n=unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,None)};
        if n>0{
            let mut result=vec![0u16;n as usize];
            if unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,Some(&mut result))}==n{
                return String::from_utf16(&result).map_err(io::Error::other);
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData,"invalid translation encoding"))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn preferred_language_overrides_default_and_english(){
        let text="[en-US]\nMenu.Programs=Programs\nMenu.Exit=Exit\n[default]\nMenu.Help=Help\n[zh-CN]\nMenu.Programs=全部程序\nMenu.Help=帮助";
        let tr=Translations::from_text(text,"Menu.Help=使用说明","zh-CN");
        assert_eq!(tr.find("Menu.Programs"),Some("全部程序"));
        assert_eq!(tr.find("Menu.Help"),Some("使用说明"));
        assert_eq!(tr.find("Menu.Exit"),Some("Exit"));
        assert_eq!(tr.find("Menu.Other"),None);
    }
}


/// RustStart's own strings, separate from the source project's Menu.* keys.
pub fn english_ui(label:&str)->Option<&'static str>{
    use std::{collections::HashMap,sync::OnceLock};
    static EN:OnceLock<HashMap<String,String>>=OnceLock::new();
    EN.get_or_init(||serde_json::from_str(include_str!("ui_en.json")).expect("bundled English UI translations")).get(label).map(String::as_str)
}

/// Open-Shell uses the active UI language for RTL layout. Preserve that
/// direction independently of the Windows display language and taskbar.
pub fn rtl_language(locale:&str)->bool{
    let tag=locale.to_ascii_lowercase();
    let parts=tag.split(['-','_']).collect::<Vec<_>>();
    if parts.contains(&"latn"){return false;}
    parts.contains(&"arab")||parts.contains(&"hebr")||matches!(parts.first().copied(),Some("ar"|"fa"|"he"|"iw"|"ur"|"ps"|"dv"|"yi"|"ckb"))
}
#[test]fn direction_follows_script_and_language(){
    assert!(rtl_language("ar-SA")&&rtl_language("he-IL")&&rtl_language("ku-Arab"));
    assert!(!rtl_language("zh-CN")&&!rtl_language("ku-Latn")&&!rtl_language("fa-Latn"));
}
