//! Compare stable RustStart releases only. Never treat preview versions or
//! the upstream Open-Shell C++ releases as a RustStart update.
use serde::Deserialize;
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Available {pub tag:String,pub url:String}
#[derive(Deserialize)]
struct Release {tag_name:String,html_url:String,draft:bool,prerelease:bool}
fn version(text:&str)->Option<[u32;3]>{
    let mut pieces=text.trim_start_matches('v').split('.');
    let mut result=[0;3];
    for n in &mut result{*n=pieces.next()?.parse().ok()?;}
    pieces.next().is_none().then_some(result)
}
pub fn available(json:&str,current:&str)->Result<Option<Available>,String>{
    let release:Release=serde_json::from_str(json).map_err(|e|e.to_string())?;
    if release.draft||release.prerelease{return Ok(None);}
    let Some(next)=version(&release.tag_name)else{return Ok(None);};
    let current=version(current).ok_or("无法识别本地版本")?;
    let expected=format!("https://github.com/YuukiRitoTeng/RustStart/releases/tag/{}",release.tag_name);
    if release.html_url!=expected{return Err("版本更新地址不属于 RustStart 仓库".into());}
    Ok((next>current).then_some(Available{tag:release.tag_name,url:release.html_url}))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn stable_own_release_only(){
        let json=r#"{"tag_name":"v0.2.0","html_url":"https://github.com/YuukiRitoTeng/RustStart/releases/tag/v0.2.0","draft":false,"prerelease":false}"#;
        assert!(available(json,"0.1.0").unwrap().is_some());
        assert!(available(json,"0.2.0").unwrap().is_none());
        assert!(available(&json.replace("v0.2.0","v0.2.0-preview.1"),"0.1.0").unwrap().is_none());
        assert!(available(&json.replace("YuukiRitoTeng/RustStart","other/project"),"0.1.0").is_err());
    }
}
