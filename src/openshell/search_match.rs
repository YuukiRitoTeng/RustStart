//! Source semantics from CSearchManager::SearchItem::MatchTextInt.
//! Windows integration supplies the linguistic predicate; portable tests use
//! the same tokenization with a case-insensitive matcher.
use super::settings_text::tokens;
pub fn matches_with(query:&str,text:&str,subword:bool,find:impl Fn(&str,&str,bool)->bool)->bool{
    if text.is_empty(){return false;}
    for token in tokens(query," "){
        if token.is_empty(){continue;}
        let found=if subword {find(text,&token,false)}else{
            text.split(|c:char|" \t.,$&[]{}();|".contains(c)).filter(|w|!w.is_empty()).any(|word|find(word,&token,true))
        };
        if !found{return false;}
    }
    true
}
pub fn matches(query:&str,text:&str,subword:bool)->bool{
    matches_with(query,text,subword,|text,token,prefix|{
        let text=text.to_lowercase();let token=token.to_lowercase();
        if prefix{text.starts_with(&token)}else{text.contains(&token)}
    })
}
/// Source ParseAutoCompletePath distinguishes a drive, a UNC folder or an
/// environment-variable-prefixed path from a normal application query.
pub fn autocomplete_path(input:&str)->Option<(String,String)>{
    let input=input.trim_start().replace('/',"\\");
    if input.contains('\0') || input.starts_with(r"\\?\") || input.starts_with(r"\\.\"){return None;}
    let bytes=input.as_bytes();
    let drive=bytes.len()>=2&&bytes[0].is_ascii_alphabetic()&&bytes[1]==b':';
    let unc=input.starts_with(r"\\");
    let env=input.starts_with('%');
    if drive&&input.len()==2{return Some((format!("{input}\\"),String::new()));}
    let split=input.rfind('\\')?;
    if !(drive&&split>=2||unc&&split>1||env&&split>0){return None;}
    let directory=if drive&&split==2{input[..=split].to_owned()}else{input[..split].to_owned()};
    Some((directory,input[split+1..].to_owned()))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn path_completion_distinguishes_search_terms_and_devices(){
        assert_eq!(autocomplete_path(r"C:\Users\Doc"),Some((r"C:\Users".into(),"Doc".into())));
        assert_eq!(autocomplete_path(r"C:\"),Some((r"C:\".into(),String::new())));
        assert_eq!(autocomplete_path("d:"),Some((r"d:\".into(),String::new())));
        assert_eq!(autocomplete_path(r"\\server\share\fil"),Some((r"\\server\share".into(),"fil".into())));
        assert_eq!(autocomplete_path(r"%USERPROFILE%\Des"),Some(("%USERPROFILE%".into(),"Des".into())));
        assert!(autocomplete_path("visual studio").is_none());
        assert!(autocomplete_path(r"\\.\PhysicalDrive0").is_none());
    }
    #[test]fn source_token_semantics(){
        assert!(matches("visual code","Visual Studio Code",false));
        assert!(!matches("dio","Visual Studio Code",false));
        assert!(matches("dio","Visual Studio Code",true));
        assert!(matches("\"Studio Code\"","Visual Studio Code",true));
        assert!(matches("工具","开发工具",true));
    }
}
