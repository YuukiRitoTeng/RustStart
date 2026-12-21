//! Compare stable RustStart releases only. Never treat preview versions or
//! the upstream Open-Shell C++ releases as a RustStart update.
use serde::Deserialize;
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Available {pub tag:String,pub url:String,pub installable:bool}
#[derive(Deserialize)]
struct Asset {name:String,browser_download_url:String,size:u64}
#[derive(Deserialize)]
struct Release {tag_name:String,html_url:String,draft:bool,prerelease:bool,#[serde(default)] assets:Vec<Asset>}
pub fn version(text:&str)->Option<[u32;3]>{
    let mut pieces=text.strip_prefix('v').unwrap_or(text).split('.');
    let mut result=[0;3];
    for n in &mut result{let part=pieces.next()?;if part.is_empty()||!part.bytes().all(|b|b.is_ascii_digit()){return None;}*n=part.parse().ok()?;}
    pieces.next().is_none().then_some(result)
}
pub fn available(json:&str,current:&str)->Result<Option<Available>,String>{
    let release:Release=serde_json::from_str(json).map_err(|e|e.to_string())?;
    if release.draft||release.prerelease{return Ok(None);}
    let Some(next)=version(&release.tag_name)else{return Ok(None);};
    let current=version(current).ok_or("无法识别本地版本")?;
    let expected=format!("https://github.com/YuukiRitoTeng/RustStart/releases/tag/{}",release.tag_name);
    if release.html_url!=expected{return Err("版本更新地址不属于 RustStart 仓库".into());}
    let prefix=format!("https://github.com/YuukiRitoTeng/RustStart/releases/download/{}/",release.tag_name);
    let asset=|name:&str,max:u64|release.assets.iter().any(|a|a.name==name&&a.browser_download_url==format!("{prefix}{name}")&&a.size>0&&a.size<=max);
    let installable=asset("ruststart.exe",128*1024*1024)&&asset("ruststart.exe.sha256",4096);
    Ok((next>current).then_some(Available{tag:release.tag_name,url:release.html_url,installable}))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn installable_only_for_exact_own_assets(){
        let json=r#"{"tag_name":"v0.2.0","html_url":"https://github.com/YuukiRitoTeng/RustStart/releases/tag/v0.2.0","draft":false,"prerelease":false,"assets":[{"name":"ruststart.exe","browser_download_url":"https://github.com/YuukiRitoTeng/RustStart/releases/download/v0.2.0/ruststart.exe","size":100},{"name":"ruststart.exe.sha256","browser_download_url":"https://github.com/YuukiRitoTeng/RustStart/releases/download/v0.2.0/ruststart.exe.sha256","size":64}]}"#;
        assert!(available(json,"0.1.0").unwrap().unwrap().installable);
        assert!(!available(&json.replace("/download/v0.2.0/ruststart.exe","/download/v0.1.0/ruststart.exe"),"0.1.0").unwrap().unwrap().installable);
    }
    #[test]fn stable_own_release_only(){
        let json=r#"{"tag_name":"v0.2.0","html_url":"https://github.com/YuukiRitoTeng/RustStart/releases/tag/v0.2.0","draft":false,"prerelease":false}"#;
        assert!(available(json,"0.1.0").unwrap().is_some());
        assert!(available(json,"0.2.0").unwrap().is_none());
        assert!(available(&json.replace("v0.2.0","v0.2.0-preview.1"),"0.1.0").unwrap().is_none());
        assert!(available(&json.replace("YuukiRitoTeng/RustStart","other/project"),"0.1.0").is_err());
    }
}
