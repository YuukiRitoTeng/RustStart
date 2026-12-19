//! Windows PCSettings manifest reader, following ModernSettings.cpp and
//! ModernSettingsContextMenu.cpp. Since Windows 11 24H2 identifiers may be
//! nested under SettingIdentity/SettingPaths/Path.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ModernSetting{
    pub filename:String,pub description:String,pub keywords:String,
    pub deep_link:String,pub page:String,pub host:String,pub group:String,pub setting:String,
    pub icon:String,pub glyph:String,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum Activation { Shell(String), Page(String), Legacy(String) }
impl ModernSetting{
    pub fn activation(&self)->Option<Activation>{
        if self.host.eq_ignore_ascii_case("{6E6DDBCB-9C89-434B-A994-D5F22239523B}"){
            return (!self.deep_link.is_empty()).then(||Activation::Shell(format!("windowsdefender://{}",self.deep_link)));
        }
        if self.host.eq_ignore_ascii_case("{7E0522FC-1AC4-41CA-AFD0-3610417A9C41}"){
            return (!self.page.is_empty()).then(||Activation::Shell(format!("shell:::{}",self.page)));
        }
        if self.host.eq_ignore_ascii_case("{12B1697E-D3A0-4DBC-B568-CCF64A3F934D}"){
            return (!self.deep_link.is_empty()).then(||if self.deep_link.starts_with("shell:::"){Activation::Shell(self.deep_link.clone())}else{Activation::Legacy(self.deep_link.clone())});
        }
        if self.page.is_empty(){return None;}
        let mut args=format!("page={}",self.page);
        if !self.setting.is_empty(){args.push_str("&target=");args.push_str(&self.setting);}
        else if !self.group.is_empty(){args.push_str("&group=");args.push_str(&self.group);}
        args.push_str("&ActivationType=Search");
        Some(Activation::Page(args))
    }
}
fn child<'a,'input>(n:roxmltree::Node<'a,'input>,tag:&str)->Option<roxmltree::Node<'a,'input>>{
    n.children().find(|n|n.has_tag_name(tag))
}
fn field(n:Option<roxmltree::Node<'_,'_>>,key:&str,translate:&impl Fn(&str)->String)->String{
    let raw=n.and_then(|n|child(n,key)).and_then(|n|n.text()).unwrap_or("").trim();
    if raw.starts_with("@@"){
        // Source strips the first @ and resolves each consecutive resource.
        let mut value=String::new();let mut s=&raw[1..];
        while !s.is_empty(){
            let end=s[1..].find('@').map(|i|i+1).unwrap_or(s.len());
            value.push_str(&translate(&s[..end]));s=&s[end..];
        }
        value
    }else if raw.starts_with('@'){translate(raw)}else{raw.to_owned()}
}
pub fn parse_manifest(text:&str,translate:impl Fn(&str)->String)->Result<Vec<ModernSetting>,String>{
    let doc=roxmltree::Document::parse(text).map_err(|e|e.to_string())?;
    let root=doc.root_element();
    if !root.has_tag_name("PCSettings"){return Err("Windows settings manifest root mismatch".into());}
    let mut out=Vec::new();
    for n in root.children().filter(|n|n.is_element()){
        let app=child(n,"ApplicationInformation");let identity=child(n,"SettingIdentity");
        let path=identity.and_then(|i|child(i,"SettingPaths")).and_then(|p|child(p,"Path"));
        let info=child(n,"SettingInformation");
        let get_id=|key|{let value=field(path,key,&translate);let old=field(identity,key,&translate);if old.is_empty(){value}else{old}};
        let mut description=field(info,"Description",&translate);
        if description.is_empty(){description=field(info,"Name",&translate);}
        let row=ModernSetting{filename:field(Some(n),"Filename",&translate),description,
            keywords:["HighKeywords","LowKeywords","Keywords"].map(|key|field(info,key,&translate)).join(" "),
            deep_link:field(app,"DeepLink",&translate),page:get_id("PageID"),host:get_id("HostID"),
            group:get_id("GroupID"),setting:get_id("SettingID"),icon:field(app,"Icon",&translate),glyph:field(app,"Glyph",&translate)};
        if !row.filename.is_empty()&&!row.description.is_empty()&&row.activation().is_some(){out.push(row);}
    }
    // Same precedence as source: newer filename wins when descriptions coincide.
    out.sort_by(|a,b|a.description.cmp(&b.description).then_with(||b.filename.cmp(&a.filename)));
    out.dedup_by(|a,b|a.description==b.description);
    Ok(out)
}
#[cfg(test)]mod tests{
    use super::*;
    #[test] fn parses_old_and_24h2_identity_and_localization(){
        let text=r#"<PCSettings><Setting><Filename>A</Filename><SettingIdentity><PageID>display</PageID></SettingIdentity><SettingInformation><Name>@@display@name</Name></SettingInformation></Setting><Setting><Filename>A-2</Filename><SettingIdentity><SettingPaths><Path><PageID>display</PageID><SettingID>scale</SettingID></Path></SettingPaths></SettingIdentity><SettingInformation><Description>Display Name</Description><HighKeywords>screen</HighKeywords></SettingInformation></Setting><Setting><Filename>B</Filename><ApplicationInformation><DeepLink>threat</DeepLink></ApplicationInformation><SettingIdentity><HostID>{6E6DDBCB-9C89-434B-A994-D5F22239523B}</HostID></SettingIdentity><SettingInformation><Name>Security</Name></SettingInformation></Setting></PCSettings>"#;
        let rows=parse_manifest(text,|v|match v{"@display"=>"Display ".into(),"@name"=>"Name".into(),_=>String::new()}).unwrap();
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0].filename,"A-2");
        assert_eq!(rows[0].activation(),Some(Activation::Page("page=display&target=scale&ActivationType=Search".into())));
        assert_eq!(rows[1].activation(),Some(Activation::Shell("windowsdefender://threat".into())));
    }
}
