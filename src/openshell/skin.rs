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
#[derive(Clone,Copy,PartialEq,Eq)]
enum OptionKind{Bool,Number,Text,Color,Image}
struct SkinOption{kind:OptionKind,name:String,default:bool,condition:String,disabled:String,group:Option<usize>,active:bool}
pub struct EvaluatedSkin{pub settings:SettingsText,pub images:Vec<String>}
fn option_fields(text:&str)->Vec<String>{
    let mut quoted=false;let mut start=0;let mut fields=Vec::new();
    let clean=|s:&str|s.trim().trim_matches('"').to_owned();
    for (i,c) in text.char_indices(){
        if c=='"'{quoted=!quoted;}
        if c==','&&!quoted{fields.push(clean(&text[start..i]));start=i+1;}
    }
    fields.push(clean(&text[start..]));fields
}
/// Source SkinManager::ComputeOptionStates: resolve radio groups first, then
/// conditional options in declaration order, then substitute active value macros.
pub fn evaluate(text:&str,options:&str,flags:&[&str])->EvaluatedSkin{
    let explicit=SettingsText::parse(options);
    let mut groups=Vec::<Vec<String>>::new();let mut entries=Vec::<SkinOption>::new();
    for line in text.lines(){
        let line=line.trim();
        let Some((kind,body))=[("OPTION ",OptionKind::Bool),("OPTION_NUMBER ",OptionKind::Number),("OPTION_STRING ",OptionKind::Text),("OPTION_COLOR ",OptionKind::Color),("OPTION_IMAGE ",OptionKind::Image)].into_iter().find_map(|(prefix,kind)|{
            line.get(..prefix.len()).filter(|s|s.eq_ignore_ascii_case(prefix)).map(|_|(kind,&line[prefix.len()..]))
        })else{continue;};
        let Some((name,values))=body.split_once('=')else{continue;};
        let name=name.trim();
        let values=option_fields(values);
        if name.is_empty()||values.first().is_none_or(|label|label.is_empty()){continue;}
        let default=values.get(1).is_some_and(|v|v.parse::<i32>().unwrap_or(0)!=0);
        let condition=values.get(2).cloned().unwrap_or_default();
        let disabled=values.get(3).cloned().unwrap_or_default();
        if kind==OptionKind::Bool&&name.eq_ignore_ascii_case("RADIOGROUP"){groups.push(tokens(&condition," \t|"));continue;}
        let group=groups.iter().rposition(|g|g.iter().any(|n|n.eq_ignore_ascii_case(name)));
        let value=explicit.find_direct(name);
        let active=if kind==OptionKind::Bool{value.map_or(default,|v|v.trim()=="1")}else{value.is_some()||default};
        entries.push(SkinOption{kind,name:name.into(),default,condition,disabled,group,active});
    }
    for i in 0..groups.len(){
        let members=entries.iter().enumerate().filter(|(_,o)|o.group==Some(i)).map(|(i,_)|i).collect::<Vec<_>>();
        if members.iter().filter(|i|entries[**i].active).count()!=1{
            let selected=members.iter().copied().find(|i|entries[*i].default).or_else(||members.first().copied());
            for j in members{entries[j].active=Some(j)==selected;}
        }
    }
    let mut enabled=flags.iter().map(|s|s.to_string()).collect::<Vec<_>>();
    let mut macros=Vec::<(String,String)>::new();let mut images=Vec::new();
    for option in entries{
        if option.name.eq_ignore_ascii_case("TWO_COLUMNS"){continue;}
        let refs=enabled.iter().map(String::as_str).collect::<Vec<_>>();
        let available=option.group.is_some()||option.condition.is_empty()||eval_condition(&option.condition,&refs)==Ok(true);
        let explicit_value=explicit.find_direct(&option.name);
        let active=if option.group.is_some(){option.active}
            else if option.kind==OptionKind::Bool{if available{option.active}else{option.disabled=="1"}}
            else{available&&explicit_value.is_some()};
        if !active{continue;}
        if option.kind!=OptionKind::Bool{
            let raw=explicit_value.unwrap_or(&option.disabled);
            let value=match option.kind{
                OptionKind::Image=>if raw.is_empty(){"0".into()}else{let value=format!("@{}",images.len());images.push(raw.to_owned());value},
                OptionKind::Color=>if raw.starts_with('#'){raw.to_owned()}else{
                    let bgr=u32::from_str_radix(raw.trim().trim_start_matches("0x"),16).unwrap_or(0);
                    format!("#{:06X}",((bgr&255)<<16)|(bgr&0xff00)|((bgr>>16)&255))
                },
                _=>raw.to_owned(),
            };
            macros.push((option.name.clone(),value));
        }
        enabled.push(option.name);
    }
    let refs=enabled.iter().map(String::as_str).collect::<Vec<_>>();
    let mut settings=SettingsText::parse(text).filter_conditions(&refs);
    let refs=macros.iter().map(|(k,v)|(k.as_str(),v.as_str())).collect::<Vec<_>>();
    settings.apply_macros(&refs);
    EvaluatedSkin{settings,images}
}
pub fn effective_settings(text:&str,options:&str,two_columns:bool)->SettingsText{
    evaluate(text,options,if two_columns{&["TWO_COLUMNS"]}else{&[]}).settings
}
pub fn theme(text:&str,options:&str,two_columns:bool)->Theme{
    theme_from_settings(&effective_settings(text,options,two_columns))
}
pub fn theme_from_settings(settings:&SettingsText)->Theme{
    let mut result=Theme::default();
    result.main=color(settings,"Main_background").unwrap_or(result.main);
    result.text=color(settings,"Main_text_color").unwrap_or(result.text);
    result.secondary=color(settings,"Main2_background").unwrap_or(result.main);
    result.secondary_text=color(settings,"Main2_text_color").or_else(||color(settings,"Main_text_color2")).unwrap_or(result.text);
    result.submenu=color(settings,"Submenu_background").unwrap_or(result.main);
    result.submenu_text=color(settings,"Submenu_text_color").unwrap_or(result.text);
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
    #[test]fn source_radio_and_custom_macros_follow_conditions(){
        let source="OPTION RADIOGROUP=Mode,0, \"LIGHT DARK\"\nOPTION LIGHT=Light,1\nOPTION DARK=Dark,0\nOPTION_NUMBER SIZE=Size,0,DARK\nOPTION_COLOR ACCENT=Accent,0,DARK\nOPTION_IMAGE PHOTO=Picture,0,DARK\n[LIGHT]\nMain_background=#ffffff\n[DARK]\nMain_background=@ACCENT@\nMain_padding=@SIZE@,2,3,4\nMain_bitmap=@PHOTO@";
        let values=evaluate(source,"LIGHT=0\nDARK=1\nSIZE=12\nACCENT=112233\nPHOTO=C:\\image.png",&[]);
        assert_eq!(values.settings.find("Main_background"),Some("#332211"));
        assert_eq!(values.settings.find("Main_bitmap"),Some("@0"));
        assert_eq!(values.images,[r"C:\image.png"]);
        assert_eq!(theme_from_settings(&values.settings).padding,[12,2,3,4]);
        let default=evaluate(source,"LIGHT=1\nDARK=1",&[]);
        assert_eq!(default.settings.find("Main_background"),Some("#ffffff"));
    }
    #[test]fn variation_and_condition_values_are_applied(){
        let source="Variation1=1, \"Light\"\nVariation2=2, \"Dark mode\"\nOPTION DARK=Dark,0\nMain_background=#ffffff\nMain_text_color=#111111,#333333\nMain_padding=1,2,3,4\n[DARK]\nMain_background=#182934\n[TWO_COLUMNS]\nMain2_text_color=#abcdef";
        assert_eq!(variation_id(source,"dark mode"),Some(2));
        let theme=theme(source,"DARK=1",true);
        assert_eq!(theme.main,0x182934);assert_eq!(theme.text,0x111111);assert_eq!(theme.padding,[1,2,3,4]);assert_eq!(theme.secondary_text,0xabcdef);
    }
}
