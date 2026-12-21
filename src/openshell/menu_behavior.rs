//! Source menu settings with bounded geometry and timing. Values follow
//! Open-Shell SettingsUI.cpp and MenuContainer.cpp, not taskbar settings.
use super::{runtime_settings::RuntimeSettings,custom_menu::MenuStyle};
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Mnemonic { Select, Run, OpenJumps }
pub fn mnemonic(settings:&RuntimeSettings,has_jumps:bool)->Mnemonic{
    if !has_jumps||!settings.boolean("EnableJumplists",true){return Mnemonic::Run;}
    match settings.integer("JumplistKeys",0){0=>Mnemonic::Select,2=>Mnemonic::OpenJumps,_=>Mnemonic::Run}
}
pub fn hover_delay(settings:&RuntimeSettings,system_delay:u32,programs:bool,split:bool)->u64{
    let main=settings.integer("MenuDelay",-1);
    let main=if main<0{i64::from(system_delay)}else{main}.clamp(0,5000);
    let ratio=if programs{settings.integer("ProgramsMenuDelay",200)}else if split{settings.integer("SplitMenuDelay",200)}else{100};
    (if main==0&&(programs||split){100}else{main} * ratio.clamp(0,1000)/100).clamp(0,5000) as u64
}
/// Source MenuContainer uses the font's average character width, not the
/// maximum column width as a fixed size. GPUI uses a logical-pixel estimate.
pub fn secondary_width(settings:&RuntimeSettings,font:f32)->f32{
    let avg=(font*0.52).clamp(5.,14.);
    if settings.style()==MenuStyle::Classic1{0.}else{(avg*22.+24.).clamp(140.,300.)}
}
pub fn root_size(settings:&RuntimeSettings,font:f32)->(i32,i32){
    let char_width=(font*0.52).clamp(5.,14.);
    let classic_width=(settings.integer("MaxMainMenuWidth",60).clamp(20,180) as f32*char_width+40.).min(char_width*32.+40.);
    let width=match settings.style(){
        MenuStyle::Classic1=>classic_width,
        MenuStyle::Classic2=>classic_width+secondary_width(settings,font),
        MenuStyle::Win7=>settings.integer("ProgramsWidth",40).clamp(20,160) as f32*char_width+secondary_width(settings,font)+24.,
    };
    let height=if settings.style()==MenuStyle::Win7{settings.integer("MinMainHeight",20).clamp(8,80) as f32*(font+10.).max(22.)+75.}else{(font+12.)*19.+24.};
    (width.round().clamp(200.,1600.)as i32,height.round().clamp(260.,1800.)as i32)
}
pub fn submenu_width(settings:&RuntimeSettings,font:f32)->f32{
    (settings.integer("MaxMenuWidth",60).clamp(12,160) as f32*(font*0.55).clamp(5.,20.)+44.).clamp(180.,1000.)
}
/// COLOR settings are Win32 COLORREF (BGR); GPUI uses RGB.
pub fn glass_color(settings:&RuntimeSettings,skin:u32)->u32{
    if !settings.boolean("EnableGlass",true)||!settings.boolean("GlassOverride",false){return skin;}
    let bgr=settings.integer("GlassColor",0) as u32;
    let rgb=((bgr&255)<<16)|(bgr&0xff00)|((bgr>>16)&255);
    let strength=settings.integer("GlassIntensity",0).clamp(0,100) as u32;
    let mix=|shift:u32|(((skin>>shift)&255)*(100-strength)+((rgb>>shift)&255)*strength)/100;
    (mix(16)<<16)|(mix(8)<<8)|mix(0)
}
pub fn opacity(settings:&RuntimeSettings)->u32{
    if !settings.boolean("EnableGlass",true){return 255;}
    let value=settings.integer("GlassOpacity",50).clamp(20,100);
    let value=if settings.boolean("GlassOverride",false){(value+settings.integer("GlassBlending",0).clamp(0,100)).min(100)}else{value};
    (value*255/100) as u32
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::openshell::runtime_settings::SettingValue;
    #[test]fn delay_uses_system_and_source_percentages(){
        let mut s=RuntimeSettings::default();
        assert_eq!(hover_delay(&s,350,false,false),350);
        assert_eq!(hover_delay(&s,350,false,true),700);
        s.set("MenuDelay",SettingValue::Int(0)).unwrap();
        assert_eq!(hover_delay(&s,400,true,false),200);
        assert_eq!(hover_delay(&s,400,false,false),0);
    }
    #[test]fn mnemonic_respects_enabled_jumplists(){
        let mut s=RuntimeSettings::default();
        s.set("EnableJumplists",SettingValue::Bool(true)).unwrap();
        s.set("JumplistKeys",SettingValue::Int(2)).unwrap();
        assert_eq!(mnemonic(&s,true),Mnemonic::OpenJumps);
        assert_eq!(mnemonic(&s,false),Mnemonic::Run);
    }
    #[test]fn three_source_layouts_keep_distinct_compact_geometry(){
        let mut s=RuntimeSettings::default();
        let mut sizes=Vec::new();
        for style in 0..=2{
            s.set("MenuStyle",SettingValue::Int(style)).unwrap();
            let layout=s.menu();
            let search=layout.items.iter().filter(|i|i.is_command("search_box")).count();
            let programs=layout.items.iter().filter(|i|i.is_command("programs")).count();
            assert_eq!((search,programs),(1,1));
            assert!(layout.items.iter().any(|i|i.is_command("shutdown_box")));
            let split=layout.items.iter().position(|i|i.kind==super::super::custom_menu::ItemKind::ColumnBreak).unwrap();
            let search=layout.items.iter().position(|i|i.is_command("search_box")).unwrap();
            if style!=0{assert!(search<split);}
            sizes.push(root_size(&s,12.));
        }
        assert!(sizes[0].0<sizes[1].0&&sizes[0].0<sizes[2].0);
        assert!(sizes[2].0<600&&sizes[2].1<650);
    }
    #[test]fn geometry_is_bounded_at_extreme_values(){
        let s=RuntimeSettings::default();
        let (w,h)=root_size(&s,14.);
        assert!((200..=1600).contains(&w)&&(260..=1800).contains(&h));
        assert!((180. ..=1000.).contains(&submenu_width(&s,14.)));
    }
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum AnimationKind{Fade,Slide}
#[derive(Debug,Clone,Copy)]
pub struct Animation{pub kind:AnimationKind,pub millis:u64}
impl Animation{
    pub fn visual(self,elapsed:u64)->(f32,f32){
        let t=(elapsed as f32/self.millis.max(1) as f32).clamp(0.,1.);
        let progress=1.-(1.-t).powi(3);
        match self.kind{AnimationKind::Fade=>(progress,0.),AnimationKind::Slide=>(1.,16.*(1.-progress))}
    }
}
pub fn animation(settings:&RuntimeSettings,submenu:bool,system:Option<AnimationKind>,random:bool)->Option<Animation>{
    let (key,speed)=if submenu{("SubMenuAnimation","SubMenuAnimationSpeed")}else{("MainMenuAnimation","MainMenuAnimationSpeed")};
    let kind=match settings.integer(key,-1){
        -1=>system?,0=>return None,1=>AnimationKind::Fade,2=>AnimationKind::Slide,
        3=>if random{AnimationKind::Fade}else{AnimationKind::Slide},_=>return None,
    };
    let millis=settings.integer(speed,200).clamp(0,2000) as u64;
    (millis>0).then_some(Animation{kind,millis})
}
/// The source parses "show,hide" in milliseconds; zero hide disables tips.
pub fn infotip_delay(settings:&RuntimeSettings,folder:bool)->Option<(u64,u64)>{
    let fallback=if folder{(0,0)}else{(400,4000)};
    let key=if folder{"FolderInfotipDelay"}else{"InfotipDelay"};
    let text=settings.text(key).unwrap_or_default();
    let mut times=text.split(|c:char|c==','||c.is_whitespace()).filter(|s|!s.is_empty());
    let mut get=|default:u64|times.next().and_then(|s|s.parse::<u64>().ok()).unwrap_or(default).min(30000);
    let show=get(fallback.0);let hide=get(fallback.1);
    (hide>0).then_some((show,hide))
}
#[cfg(test)]
mod timing_tests{
    use super::*;
    use crate::openshell::runtime_settings::SettingValue;
    #[test]fn animation_and_tip_timing(){
        let mut s=RuntimeSettings::default();
        assert_eq!(infotip_delay(&s,false),Some((400,4000)));
        assert_eq!(infotip_delay(&s,true),None);
        s.set("InfotipDelay",SettingValue::Text("100,900".into())).unwrap();
        assert_eq!(infotip_delay(&s,false),Some((100,900)));
        s.set("MainMenuAnimation",SettingValue::Int(2)).unwrap();
        let a=animation(&s,false,None,false).unwrap();
        assert_eq!(a.visual(0),(1.,16.));
        assert_eq!(a.visual(a.millis),(1.,0.));
    }
}

/// MenuContainer multi-column mode; auto falls back to scrolling when the
/// columns would not fit the monitor work area.
pub fn program_columns(count:usize,rows:usize,column_width:f32,work_width:f32,mode:i64)->usize{
    let wanted=count.div_ceil(rows.max(1)).max(1);
    let fit=(work_width/column_width.max(1.)).floor().max(1.) as usize;
    match mode{1=>wanted.min(fit).min(16),2 if wanted<=fit=>wanted.min(16),_=>1}
}
#[test]fn column_layout_uses_screen_space(){
    assert_eq!(program_columns(50,20,200.,1000.,0),1);
    assert_eq!(program_columns(50,20,200.,1000.,2),3);
    assert_eq!(program_columns(50,20,200.,400.,2),1);
    assert_eq!(program_columns(50,20,200.,400.,1),2);
}
