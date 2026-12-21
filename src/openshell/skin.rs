//! GPUI theme values derived from the textual Open-Shell skin format.
//! Source colors are RGB hex; Win32 COLORREF is converted only at the adapter.
use super::{settings_text::{SettingsText,tokens,eval_condition},skin_bitmap::Background};
#[derive(Clone,Debug)]
pub struct Theme{
    pub main:u32,pub text:u32,pub secondary:u32,pub secondary_text:u32,
    pub padding:[i32;4],pub font:Option<String>,pub font_size:Option<f32>,
    pub secondary_padding:[i32;4],pub submenu_padding:[i32;4],
    pub secondary_font:Option<String>,pub secondary_font_size:Option<f32>,
    pub submenu_font:Option<String>,pub submenu_font_size:Option<f32>,
    pub main_bitmap:Option<Background>,pub search_bitmap:Option<Background>,pub jump_bitmap:Option<Background>,pub submenu_bitmap:Option<Background>,
    pub submenu:u32,pub submenu_text:u32,
    pub selection:u32,pub selection_text:u32,pub secondary_selection:u32,pub secondary_selection_text:u32,
    pub submenu_selection:u32,pub submenu_selection_text:u32,
    pub touch:bool,
    pub large_icons:bool,pub secondary_no_icons:bool,pub row_padding:[i32;4],pub secondary_row_padding:[i32;4],pub user_image_size:i32,
}
impl Default for Theme{
    fn default()->Self{Self{main:0x182934,text:0xeaf4f5,secondary:0x293c44,secondary_text:0xeaf4f5,padding:[16;4],font:None,font_size:None,secondary_padding:[8;4],submenu_padding:[8;4],secondary_font:None,secondary_font_size:None,submenu_font:None,submenu_font_size:None,main_bitmap:None,search_bitmap:None,jump_bitmap:None,submenu_bitmap:None,submenu:0x182934,submenu_text:0xeaf4f5,selection:0x47636a,selection_text:0xf2fbfa,secondary_selection:0x47636a,secondary_selection_text:0xf2fbfa,submenu_selection:0x527a85,submenu_selection_text:0xf2fbfa,touch:false,large_icons:true,secondary_no_icons:false,row_padding:[4;4],secondary_row_padding:[4;4],user_image_size:0}}
}
/// Source SkinManager color fallback chain: system/immersive names followed
/// by a literal RGB fallback. A lookup failure never fabricates a color.
pub fn resolve_color(value:&str,lookup:&impl Fn(&str)->Option<u32>)->Option<u32>{
    if let Some(names)=value.strip_prefix('$'){
        for name in names.split('|'){
            let name=name.trim().trim_start_matches('$');
            if let Some(hex)=name.strip_prefix('#'){
                if let Ok(rgb)=u32::from_str_radix(hex,16){return Some(0xff000000|(rgb&0xffffff));}
            }else if let Some(rgb)=lookup(name){return Some(0xff000000|(rgb&0xffffff));}
        }
        None
    }else if let Some(hex)=value.strip_prefix('#'){
        u32::from_str_radix(hex,16).ok()
    }else{value.parse::<u32>().ok()}
}
fn color(text:&SettingsText,name:&str,lookup:&impl Fn(&str)->Option<u32>)->Option<u32>{
    let first=tokens(text.find(name)?,", \t").into_iter().next()?;
    resolve_color(&first,lookup).map(|rgb|rgb&0xffffff)
}
fn selection_color(text:&SettingsText,name:&str,lookup:&impl Fn(&str)->Option<u32>)->Option<u32>{
    let value=tokens(text.find(name)?,", \t").into_iter().next()?;
    if !value.starts_with(['#','$']){return None;}
    resolve_color(&value,lookup).map(|rgb|rgb&0xffffff)
}
fn selected_text(text:&SettingsText,name:&str,lookup:&impl Fn(&str)->Option<u32>)->Option<u32>{
    let values=tokens(text.find(name)?,", \t");
    resolve_color(values.get(1)?,lookup).map(|rgb|rgb&0xffffff)
}
pub fn environment_flags(dpi:u32,touch:bool,search:bool,two_columns:bool)->Vec<&'static str>{
    let mut values=Vec::new();
    if two_columns{values.push("TWO_COLUMNS");}
    if dpi>=144{values.push("HIGH_DPI");}
    if let Some((_,flag))=[(240,"240_DPI"),(216,"216_DPI"),(192,"192_DPI"),(168,"168_DPI"),(144,"144_DPI"),(120,"120_DPI")].into_iter().find(|(d,_)|dpi>=*d){values.push(flag);}
    if touch{values.push("TOUCH_ENABLED");}
    if search{values.push("SEARCHBOX");}
    values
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
/// Check/radio controls from the same source declarations, with condition
/// resolution and mutually-exclusive radio groups for the built-in skin UI.
pub struct SkinControl{pub name:String,pub active:bool,pub available:bool,pub peers:Vec<String>}
pub fn bool_controls(text:&str,options:&str,flags:&[&str])->Vec<SkinControl>{
    let explicit=SettingsText::parse(options);let mut groups:Vec<Vec<String>>=Vec::new();let mut pending=Vec::new();
    for line in text.lines(){
        let Some((name,fields))=line.trim().strip_prefix("OPTION ").and_then(|s|s.split_once('='))else{continue;};
        let name=name.trim();let values=option_fields(fields);
        if name=="RADIOGROUP"{if let Some(m)=values.get(2){groups.push(tokens(m," \t|"));}continue;}
        let active=explicit.find_direct(name).map_or_else(||values.get(1).is_some_and(|v|v=="1"),|v|v=="1");
        let peers=groups.iter().find(|g|g.iter().any(|v|v==name)).cloned().unwrap_or_default();
        let condition=values.get(2).cloned().unwrap_or_default();
        pending.push((name.to_owned(),active,condition,peers));
    }
    // Explicit values select source radios by group; when old config does
    // not contain a unique selection, the source default wins.
    for group in &groups{
        if pending.iter().filter(|(name,active,_,_)|*active&&group.contains(name)).count()!=1{
            let selected=pending.iter().find(|(name,_,_,_)|group.contains(name)&&text.lines().any(|l|l.trim().strip_prefix(format!("OPTION {name}=").as_str()).is_some_and(|fields|option_fields(fields).get(1).is_some_and(|v|v=="1")))).map(|p|p.0.clone()).or_else(||group.first().cloned());
            for (name,active,_,_) in &mut pending{if group.contains(name){*active=selected.as_deref()==Some(name.as_str());}}
        }
    }
    let mut enabled=flags.iter().map(|v|v.to_string()).collect::<Vec<_>>();
    pending.into_iter().map(|(name,active,condition,peers)|{
        let refs=enabled.iter().map(String::as_str).collect::<Vec<_>>();
        let available=!peers.is_empty()||condition.is_empty()||eval_condition(&condition,&refs)==Ok(true);
        if active&&available{enabled.push(name.clone());}
        SkinControl{name,active:active&&available,available,peers}
    }).collect()
}
pub fn change_bool_option(current:&str,name:&str,peers:&[String],active:bool)->String{
    let mut result=current.lines().filter(|line|line.split_once('=').is_none_or(|(key,_)|key.trim()!=name&&!peers.iter().any(|p|p==key.trim()))).map(str::to_owned).collect::<Vec<_>>();
    if peers.is_empty(){result.push(format!("{name}={}",u8::from(active)));}
    else{for p in peers{result.push(format!("{p}={}",u8::from(p==name)));}}
    result.join("\n")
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
    theme_from_settings_with(settings, &|_|None)
}
pub fn theme_from_settings_with(settings:&SettingsText,lookup:&impl Fn(&str)->Option<u32>)->Theme{
    let mut result=Theme::default();
    result.main=color(settings,"Main_background",lookup).unwrap_or(result.main);
    result.text=color(settings,"Main_text_color",lookup).unwrap_or(result.text);
    result.secondary=color(settings,"Main2_background",lookup).unwrap_or(result.main);
    result.secondary_text=color(settings,"Main2_text_color",lookup).or_else(||color(settings,"Main_text_color2",lookup)).unwrap_or(result.text);
    result.submenu=color(settings,"Submenu_background",lookup).unwrap_or(result.main);
    result.submenu_text=color(settings,"Submenu_text_color",lookup).unwrap_or(result.text);
    result.selection=selection_color(settings,"Main_selection",lookup).unwrap_or(result.selection);
    result.selection_text=selected_text(settings,"Main_text_color",lookup).unwrap_or(result.selection_text);
    result.secondary_selection=selection_color(settings,"Main2_selection",lookup).unwrap_or(result.selection);
    result.secondary_selection_text=selected_text(settings,"Main2_text_color",lookup).unwrap_or(result.selection_text);
    result.submenu_selection=selection_color(settings,"Submenu_selection",lookup).unwrap_or(result.submenu_selection);
    result.submenu_selection_text=selected_text(settings,"Submenu_text_color",lookup).unwrap_or(result.selection_text);
    let padding=|name:&str,mut fallback:[i32;4]|{
        if let Some(value)=settings.find(name){
            let p=tokens(value,", \t");
            if p.len()>=4{for (i,v) in p[..4].iter().enumerate(){if let Ok(value)=v.parse::<i32>(){fallback[i]=value.clamp(0,64);}}}
        }
        fallback
    };
    let font=|name:&str|{
        let parts=settings.find(name).map(|v|tokens(v,", \t")).unwrap_or_default();
        let family=parts.first().filter(|s|!s.is_empty()&&!s.eq_ignore_ascii_case("none")).cloned();
        let size=parts.iter().skip(1).find_map(|s|s.parse::<f32>().ok()).filter(|n|*n!=0.).map(|n|(n.abs()*96./72.).clamp(10.,28.));
        (family,size)
    };
    result.large_icons=settings.find("Main_large_icons").is_none_or(|v|v!="0");
    result.secondary_no_icons=settings.find("Main_no_icons2")==Some("1");
    result.row_padding=padding("Main_icon_padding",result.row_padding);
    result.secondary_row_padding=padding("Main2_text_padding",result.secondary_row_padding);
    result.user_image_size=settings.find("User_image_size").and_then(|v|v.parse::<i32>().ok()).unwrap_or(0).clamp(0,96);
    result.padding=padding("Main_padding",result.padding);
    result.secondary_padding=padding("Main2_padding",result.secondary_padding);
    result.submenu_padding=padding("Submenu_padding",result.submenu_padding);
    (result.font,result.font_size)=font("Main_font");
    (result.secondary_font,result.secondary_font_size)=font("Main2_font");
    (result.submenu_font,result.submenu_font_size)=font("Submenu_font");
    result
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn skin_checkbox_and_radio_follow_source_options(){
        let text=include_str!("../../reference/open-shell/skins/Immersive7.json");
        let data:serde_json::Value=serde_json::from_str(text).unwrap();
        let text=data["description"].as_str().unwrap();
        let controls=bool_controls(text,"",&["TWO_COLUMNS"]);
        let dark=controls.iter().find(|c|c.name=="DARK").unwrap();
        assert!(!dark.active&&dark.available);
        let update=change_bool_option("USER_IMAGE=1",&dark.name,&dark.peers,true);
        let controls=bool_controls(text,&update,&["TWO_COLUMNS"]);
        assert!(controls.iter().find(|c|c.name=="DARK").unwrap().active);
        assert!(!controls.iter().find(|c|c.name=="AUTO").unwrap().active);
        assert!(controls.iter().find(|c|c.name=="USER_IMAGE").unwrap().active);
    }
    #[test]fn individual_menu_regions_have_their_own_padding_and_fonts(){
        let t=theme("Main_font=Segoe UI,12
Main2_font=Tahoma,10
Main2_padding=1,2,3,4
Submenu_font=Arial,9
Submenu_padding=4,3,2,1","",true);
        assert_eq!(t.secondary_padding,[1,2,3,4]);
        assert_eq!(t.submenu_padding,[4,3,2,1]);
        assert_eq!(t.submenu_font.as_deref(),Some("Arial"));
        assert_eq!(t.submenu_font_size,Some(12.));
    }
    #[test]fn source_color_fallback_and_environment_flags(){
        let lookup=|name:&str|if name=="SystemMenu"{Some(0x123456)}else{None};
        assert_eq!(resolve_color("$Unknown|$SystemMenu|#ffffff",&lookup),Some(0xff123456));
        assert_eq!(resolve_color("$Unknown|#445566",&lookup),Some(0xff445566));
        assert_eq!(resolve_color("#010203",&lookup),Some(0x010203));
        assert_eq!(environment_flags(192,true,true,true),["TWO_COLUMNS","HIGH_DPI","192_DPI","TOUCH_ENABLED","SEARCHBOX"]);
        assert_eq!(environment_flags(120,false,false,false),["120_DPI"]);
    }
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

#[cfg(test)]
mod selection_tests{
    use super::*;
    #[test]fn source_item_colors_preserve_bitmap_ids_and_fallbacks(){
        let text=SettingsText::parse("Main_selection=#223344\nMain_text_color=#ffffff,#778899\nMain2_selection=42\nSubmenu_selection=$SystemHighlight|#123456");
        let theme=theme_from_settings_with(&text,&|_|None);
        assert_eq!(theme.selection,0x223344);
        assert_eq!(theme.selection_text,0x778899);
        assert_eq!(theme.secondary_selection,0x223344);
        assert_eq!(theme.submenu_selection,0x123456);
    }
}
