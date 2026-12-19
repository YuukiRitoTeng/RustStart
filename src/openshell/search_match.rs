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
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn source_token_semantics(){
        assert!(matches("visual code","Visual Studio Code",false));
        assert!(!matches("dio","Visual Studio Code",false));
        assert!(matches("dio","Visual Studio Code",true));
        assert!(matches("\"Studio Code\"","Visual Studio Code",true));
        assert!(matches("工具","开发工具",true));
    }
}
