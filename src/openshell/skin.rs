//! GPUI theme values derived from the textual Open-Shell skin format.
//! Source colors are RGB hex; Win32 COLORREF is converted only at the adapter.
use super::{settings_text::{SettingsText,tokens,eval_condition},skin_bitmap::Background};
#[derive(Clone,Debug)]
pub struct Theme{
    pub main:u32,pub text:u32,pub secondary:u32,pub secondary_text:u32,
    pub padding:[i32;4],pub font:Option<String>,pub font_size:Option<f32>,
    pub main_bitmap:Option<Background>,pub search_bitmap:Option<Background>,pub jump_bitmap:Option<Background>,pub submenu_bitmap:Option<Background>,
    pub submenu:u32,pub submenu_text:u32,
}
impl Default for Theme{
    fn default()->Self{Self{main:0x182934,text:0xeaf4f5,secondary:0x293c44,secondary_text:0xeaf4f5,padding:[16;4],font:None,font_size:None,main_bitmap:None,search_bitmap:None,jump_bitmap:None,submenu_bitmap:None,submenu:0x182934,submenu_text:0xeaf4f5}}
}
fn color(text:&SettingsText,name:&str)->Option<u32>{
    let value=text.find(name)?;
    let first=tokens(value,", \t").first()?.to_owned();
    if let Some(hex)=first.strip_prefix('#'){
        u32::from_str_radix(hex,16).ok().map(|value|value&0xffffff)
    }else{first.parse::<u32>().ok().map(|v|v&0xffffff)}
}
pub fn variation_id(body:&str,variation:&str)->Option<u16>{
    if variation.is_empty(){return None;}
    let settings=SettingsText::parse(body);
    for i in 1..=100{
        let Some(value)=settings.find(&format!("Variation{i}"))else{break;};
        let parts=tokens(value,", \t");
        if parts.len()>=2&&parts[1].split('#').next().is_some_and(|s|s.eq_ignore_ascii_case(variation)){
            return parts[0].parse().ok();
        }
    }
    None
}
pub fn effective_settings(text:&str,options:&str,two_columns:bool)->SettingsText{
    let mut enabled=Vec::<String>::new();
    let explicit=SettingsText::parse(options);
    // OPTION declarations are processed in source order. Boolean defaults
    // and conditional options are evaluated before the skin's sections.
    for line in text.lines(){
        let line=line.trim();
        let Some(body)=line.strip_prefix("OPTION ")else{continue;};
        let Some((name,values))=body.split_once('=')else{continue;};
        let name=name.trim();if name=="RADIOGROUP"||name.is_empty(){continue;}
        let values=tokens(values,",");
        let default=values.get(1).is_some_and(|v|v.trim().parse::<i32>().unwrap_or(0)!=0);
        let active=explicit.find(name).map_or(default,|v|v!="0"&& !v.eq_ignore_ascii_case("false"));
        let condition=values.get(2).map(String::as_str).unwrap_or("").trim();
        let refs=enabled.iter().map(String::as_str).collect::<Vec<_>>();
        if active&&(condition.is_empty()||eval_condition(condition,&refs)==Ok(true)){enabled.push(name.to_owned());}
    }
    enabled.retain(|n|!n.eq_ignore_ascii_case("TWO_COLUMNS"));
    if two_columns{enabled.push("TWO_COLUMNS".into());}
    let refs=enabled.iter().map(String::as_str).collect::<Vec<_>>();
    SettingsText::parse(text).filter_conditions(&refs)
}
pub fn theme(text:&str,options:&str,two_columns:bool)->Theme{
    let settings=effective_settings(text,options,two_columns);
    let mut result=Theme::default();
    result.main=color(&settings,"Main_background").unwrap_or(result.main);
    result.text=color(&settings,"Main_text_color").unwrap_or(result.text);
    result.secondary=color(&settings,"Main2_background").unwrap_or(result.main);
    result.secondary_text=color(&settings,"Main2_text_color").or_else(||color(&settings,"Main_text_color2")).unwrap_or(result.text);
    result.submenu=color(&settings,"Submenu_background").unwrap_or(result.main);
    result.submenu_text=color(&settings,"Submenu_text_color").unwrap_or(result.text);
    if let Some(padding)=settings.find("Main_padding"){
        let p=tokens(padding,", \t");
        if p.len()>=4{for (i,v) in p[..4].iter().enumerate(){if let Ok(value)=v.parse::<i32>(){result.padding[i]=value.clamp(0,64);}}}
    }
    if let Some(font)=settings.find("Main_font"){
        let parts=tokens(font,", \t");
        result.font=parts.first().filter(|s|!s.is_empty()).cloned();
        result.font_size=parts.iter().skip(1).find_map(|s|s.parse::<f32>().ok()).filter(|n|*n>0.).map(|n|(n*96./72.).clamp(10.,28.));
    }
    result
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn variation_and_condition_values_are_applied(){
        let source="Variation1=1, \"Light\"\nVariation2=2, \"Dark mode\"\nOPTION DARK=Dark,0\nMain_background=#ffffff\nMain_text_color=#111111,#333333\nMain_padding=1,2,3,4\n[DARK]\nMain_background=#182934\n[TWO_COLUMNS]\nMain2_text_color=#abcdef";
        assert_eq!(variation_id(source,"dark mode"),Some(2));
        let theme=theme(source,"DARK=1",true);
        assert_eq!(theme.main,0x182934);assert_eq!(theme.text,0x111111);assert_eq!(theme.padding,[1,2,3,4]);assert_eq!(theme.secondary_text,0xabcdef);
    }
}
