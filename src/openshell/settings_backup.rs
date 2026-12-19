//! Open-Shell's StartMenu Settings XML schema (Settings.cpp Save/LoadSettingsXml).
//! XML is data only: no DTDs, XInclude, external resources or command execution.
//! Taskbar settings are never imported/applied. The version is the upstream
//! schema baseline, not this application's release version.
use super::{catalog::{self,SettingDeclaration},runtime_settings::{RuntimeSettings,SettingValue}};
use std::{fs,io::{self,Read,Write},path::Path};

const MAX_XML:usize=4*1024*1024;
const VERSION:&str="4.4.198";

fn eligible(s:&SettingDeclaration)->bool {
    !matches!(s.kind.as_str(),"GROUP"|"RADIO") && !s.taskbar_visual()
        && !s.declaration.contains("FLAG_SHARED") && !s.declaration.contains("FLAG_NOSAVE")
}
fn options(s:&SettingDeclaration)->impl Iterator<Item=&'static SettingDeclaration> {
    catalog::settings().iter().filter(move|r|r.kind=="RADIO" && r.parent.as_deref()==Some(s.name.as_str()) && r.group==s.group)
}
fn escape(s:&str)->String{
    let mut out=String::with_capacity(s.len());
    for c in s.chars(){match c{
        '&'=>out.push_str("&amp;"),'<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),
        '"'=>out.push_str("&quot;"),'\''=>out.push_str("&apos;"),
        '\r'=>out.push_str("&#13;"),'\n'=>out.push_str("&#10;"),'\t'=>out.push_str("&#9;"),
        c if c<' '=>out.push('\u{fffd}'),c=>out.push(c),
    }}
    out
}
pub fn to_xml(settings:&RuntimeSettings)->String{
    let mut out=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Settings component=\"StartMenu\" version=\"{VERSION}\">\n");
    for s in catalog::settings().iter().filter(|s|eligible(s)){
        let Some(value)=settings.overrides.get(&s.name)else{continue;};
        if s.kind=="MULTISTRING"{
            if let SettingValue::Text(text)=value{
                out.push_str(&format!("\t<{}>\n",s.name));
                for line in text.split_terminator('\n'){
                    out.push_str(&format!("\t\t<Line>{}</Line>\n",escape(line)));
                }
                out.push_str(&format!("\t</{}>\n",s.name));
            }
            continue;
        }
        let raw=match value{
            SettingValue::Bool(v)=>if *v{"1".into()}else{"0".into()},
            SettingValue::Int(v)=>{
                let choices=options(s).collect::<Vec<_>>();
                if choices.is_empty(){v.to_string()}
                else if let Some(choice)=usize::try_from(*v).ok().and_then(|i|choices.get(i)){choice.name.clone()}
                else{continue;}
            }
            SettingValue::Text(v)=>v.clone(),
        };
        out.push_str(&format!("\t<{} value=\"{}\"/>\n",s.name,escape(&raw)));
    }
    out.push_str("</Settings>\n");out
}

/// Apply source reset semantics only after a complete valid parse. Keep local
/// MRU/folder ordering and unsupported/taskbar values unchanged.
pub fn restore(current:&RuntimeSettings,xml:&str)->Result<(RuntimeSettings,usize),String>{
    if xml.len()>MAX_XML{return Err("XML 设置备份超过 4 MiB".into());}
    let doc=roxmltree::Document::parse(xml).map_err(|e|format!("XML 格式错误：{e}"))?;
    let root=doc.root_element();
    if root.tag_name().name()!="Settings"||root.tag_name().namespace().is_some(){
        return Err("缺少 Settings 根元素".into());
    }
    if !root.attribute("component").is_some_and(|v|v.eq_ignore_ascii_case("StartMenu")){
        return Err("该备份不是 Open-Shell StartMenu 设置".into());
    }
    let mut updated=current.clone();
    for s in catalog::settings().iter().filter(|s|eligible(s)&&!s.declaration.contains("FLAG_NORESET")){
        updated.reset(&s.name);
    }
    let mut ignored=0;
    for element in root.children().filter(|n|n.is_element()){
        let Some(s)=catalog::settings().iter().find(|s|eligible(s)&&s.name.eq_ignore_ascii_case(element.tag_name().name()))else{ignored+=1;continue;};
        let value=if s.kind=="MULTISTRING"{
            let mut text=String::new();
            for line in element.children().filter(|n|n.is_element()&&n.has_tag_name("Line")){
                for child in line.descendants().filter(|n|n.is_text()){
                    text.push_str(child.text().unwrap_or(""));
                }
                text.push('\n');
            }
            SettingValue::Text(text)
        }else{
            let Some(value)=element.attribute("value")else{ignored+=1;continue;};
            match s.kind.as_str(){
                "BOOL"=>match value.parse::<i32>(){Ok(v)=>SettingValue::Bool(v!=0),Err(_)=>{ignored+=1;continue;}},
                "INT"|"COLOR"|"HOTKEY"|"HOTKEY_ANY"=>{
                    let choices=options(s).collect::<Vec<_>>();
                    let number=if choices.is_empty(){value.parse::<i32>().ok().map(i64::from)}else{choices.iter().position(|c|c.name.eq_ignore_ascii_case(value)).map(|i|i as i64)};
                    match number{Some(n)=>SettingValue::Int(n),None=>{ignored+=1;continue;}}
                },
                _=>SettingValue::Text(value.into()),
            }
        };
        if updated.set(&s.name,value).is_err(){ignored+=1;}
    }
    Ok((updated,ignored))
}
fn decode(bytes:&[u8])->Result<String,String>{
    if bytes.starts_with(&[0xff,0xfe])||bytes.starts_with(&[0xfe,0xff]){
        let data=&bytes[2..];if data.len()%2!=0{return Err("不完整的 UTF-16 XML".into());}
        let little=bytes[0]==0xff;
        let units=data.chunks_exact(2).map(|b|if little{u16::from_le_bytes([b[0],b[1]])}else{u16::from_be_bytes([b[0],b[1]])}).collect::<Vec<_>>();
        return String::from_utf16(&units).map_err(|_|"无效 UTF-16 XML".into());
    }
    let data=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes);
    String::from_utf8(data.to_vec()).map_err(|_|"XML 必须使用 UTF-8 或带 BOM 的 UTF-16".into())
}
pub fn restore_file(current:&RuntimeSettings,path:&Path)->Result<(RuntimeSettings,usize),String>{
    let file=fs::File::open(path).map_err(|e|e.to_string())?;
    let mut bytes=Vec::new();
    file.take(MAX_XML as u64+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>MAX_XML{return Err("XML 设置备份超过 4 MiB".into());}
    restore(current,&decode(&bytes)?)
}
pub fn save_file(settings:&RuntimeSettings,path:&Path)->io::Result<()>{
    // Explicit new path; no accidental overwrite of an existing backup.
    let xml=to_xml(settings);
    if xml.len()>MAX_XML{return Err(io::Error::other("XML 设置备份超过 4 MiB"));}
    let mut file=fs::OpenOptions::new().create_new(true).write(true).open(path)?;
    if let Err(e)=file.write_all(xml.as_bytes()).and_then(|_|file.sync_all()){
        drop(file);let _=fs::remove_file(path);return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn upstream_radio_multiline_and_escape(){
        let mut original=RuntimeSettings::default();
        original.set("MenuStyle",SettingValue::Int(1)).unwrap();
        original.set("WinKey",SettingValue::Int(2)).unwrap();
        original.set("MenuItems2",SettingValue::Text("Item1.Label=测试 & <标签>\n\nItem1.Command=run\n".into())).unwrap();
        original.set("SearchFiles",SettingValue::Bool(false)).unwrap();
        let xml=to_xml(&original);
        assert!(xml.contains("MenuStyle value=\"Classic2\""));
        assert!(xml.contains("WinKey value=\"WindowsMenu\""));
        assert!(xml.contains("&amp; &lt;标签&gt;"));
        let (decoded,ignored)=restore(&RuntimeSettings::default(),&xml).unwrap();
        assert_eq!(ignored,0);assert_eq!(decoded.overrides,original.overrides);
    }
    #[test] fn rejected_backup_cannot_mutate_or_apply_taskbar(){
        let mut current=RuntimeSettings::default();
        current.set("SearchFiles",SettingValue::Bool(false)).unwrap();
        let xml=r#"<Settings component="StartMenu"><TaskbarOpacity value="0"/><MenuStyle value="Classic1"/><Future value="1"/></Settings>"#;
        let (next,ignored)=restore(&current,xml).unwrap();
        assert_eq!(ignored,2);assert!(next.boolean("SearchFiles",true));assert_eq!(next.integer("MenuStyle",2),0);
        assert!(!next.overrides.contains_key("TaskbarOpacity"));
        assert!(restore(&current,r#"<Settings component="Explorer"/>"#).is_err());
        assert!(restore(&current,r#"<!DOCTYPE Settings [<!ENTITY x SYSTEM "file:///secret">]><Settings component="StartMenu">&x;</Settings>"#).is_err());
        assert!(!current.boolean("SearchFiles",true));
    }
    #[test] fn utf16_backup(){
        let mut data=vec![0xff,0xfe];for u in "<Settings component=\"StartMenu\"/>".encode_utf16(){data.extend(u.to_le_bytes());}
        assert!(restore(&RuntimeSettings::default(),&decode(&data).unwrap()).is_ok());
    }
}
