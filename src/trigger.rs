//! Platform-independent decision logic: only a fresh standalone Windows-key tap
//! may replace Start. The hook must forward every other physical key transition.

pub const LWIN: u32 = 0x5b;
pub const RWIN: u32 = 0x5c;
pub const MAX_TAP_MS: u32 = 1500;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Tap { Plain, Shift }
fn is_shift(vk:u32)->bool{matches!(vk,0x10|0xa0|0xa1)}

pub struct WinTap {
    pressed: [bool; 256],
    candidate: Option<(u32, u32, Tap)>,
}
impl Default for WinTap {
    fn default() -> Self { Self { pressed: [false; 256], candidate: None } }
}
impl WinTap {
    fn win(vk: u32) -> bool { matches!(vk, LWIN | RWIN) }
    pub fn key_down(&mut self, vk: u32, time: u32, other_modifier_held: bool) {
        self.key_down_with_shift(vk,time,other_modifier_held,false);
    }
    /// Shift+Win is a separate explicitly configurable Start gesture. Shift
    /// must predate Win; pressing Shift after Win is not an isolated tap.
    pub fn key_down_with_shift(&mut self,vk:u32,time:u32,other_modifier_held:bool,shift_held:bool){
        let Ok(i) = usize::try_from(vk) else { self.cancel(); return; };
        if i >= self.pressed.len() { self.cancel(); return; }
        if self.pressed[i] { return; }
        if !Self::win(vk) {self.cancel();}
        if Self::win(vk) {
            let clear=self.pressed.iter().enumerate().all(|(key,pressed)| !*pressed||(shift_held&&is_shift(key as u32)));
            self.candidate=(!other_modifier_held&&clear).then_some((vk,time,if shift_held{Tap::Shift}else{Tap::Plain}));
        }
        self.pressed[i]=true;
    }
    pub fn key_up(&mut self, vk: u32, time: u32) -> bool {
        self.key_up_tap(vk,time)==Some(Tap::Plain)
    }
    pub fn key_up_tap(&mut self,vk:u32,time:u32)->Option<Tap>{
        let Ok(i) = usize::try_from(vk) else { self.cancel(); return None; };
        if i >= self.pressed.len() { self.cancel(); return None; }
        let was_pressed=self.pressed[i];
        self.pressed[i]=false;
        if !Self::win(vk){
            if is_shift(vk)&&self.candidate.is_some_and(|(_,_,tap)|tap==Tap::Shift){self.cancel();}
            return None;
        }
        let (key,started,tap)=self.candidate.take()?;
        let clear=self.pressed.iter().enumerate().all(|(key,pressed)| !*pressed||(tap==Tap::Shift&&is_shift(key as u32)));
        (was_pressed&&key==vk&&time.wrapping_sub(started)<=MAX_TAP_MS&&clear).then_some(tap)
    }
    /// Used for injected input, mouse activity and any ambiguous event.
    pub fn cancel(&mut self) { self.candidate = None; }
}

/// Open-Shell settings use the Win32 HOTKEY control encoding, not MOD_*:
/// low byte = virtual key; high byte = SHIFT(1), CONTROL(2), ALT(4), EXT(8).
/// The optional registration never uses MOD_WIN or takes a bare typing key.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Hotkey{pub vk:u8,pub modifiers:u8}
impl Hotkey{
    pub fn from_setting(value:i64)->Option<Self>{
        let value=u16::try_from(value).ok()?;
        if value&0xf000!=0{return None;}
        let vk=value as u8;let modifiers=((value>>8)as u8)&7;
        if !matches!(vk,0x30..=0x39|0x41..=0x5a|0x70..=0x87|0x1b|0x09|0x2e|0x20|0x21..=0x28|0x2d|0x60..=0x6f|0xba..=0xc0|0xdb..=0xdf)||modifiers==0{return None;}
        // Keep native Ctrl+Esc, Task Manager, switch/close and secure keys.
        if (vk==0x1b&&modifiers&2!=0)||(vk==0x09&&modifiers&4!=0)||(vk==0x73&&modifiers&4!=0)||(vk==0x2e&&modifiers&6==6){return None;}
        if modifiers==1&&!matches!(vk,0x70..=0x87){return None;}
        Some(Self{vk,modifiers})
    }
    pub fn setting(self)->i64{i64::from(self.vk)|(i64::from(self.modifiers)<<8)}
    pub fn mod_flags(self)->u32{u32::from((self.modifiers&1)<<2|(self.modifiers&2)|(self.modifiers&4)>>2)}
    pub fn format(value:i64)->String{
        let Some(key)=Self::from_setting(value)else{return String::new();};
        let mut parts=Vec::<String>::new();
        for (bit,label) in [(2,"Ctrl"),(4,"Alt"),(1,"Shift")]{if key.modifiers&bit!=0{parts.push(label.into());}}
        parts.push(match key.vk{0x30..=0x39|0x41..=0x5a=>(key.vk as char).to_string(),0x70..=0x87=>format!("F{}",key.vk-0x70+1),vk=>format!("VK{:02X}",vk)});
        parts.join("+")
    }
    pub fn parse(input:&str)->Result<i64,String>{
        if input.trim().is_empty(){return Ok(0);}
        let mut modifiers=0;let mut key=None;
        for part in input.split('+').map(|s|s.trim().to_ascii_uppercase()){
            match part.as_str(){
                "CTRL"|"CONTROL"=>modifiers|=2,"ALT"=>modifiers|=4,"SHIFT"=>modifiers|=1,
                _=>{
                    if key.is_some(){return Err("只能指定一个主键".into());}
                    key=if let Some(raw)=part.strip_prefix("VK"){u8::from_str_radix(raw,16).ok()}
                        else if part.len()==1&&part.as_bytes()[0].is_ascii_alphanumeric(){Some(part.as_bytes()[0])}
                        else if let Some(n)=part.strip_prefix('F').and_then(|v|v.parse::<u8>().ok()).filter(|n|(1..=24).contains(n)){Some(0x70+n-1)}
                        else{None};
                    if key.is_none(){return Err("主键使用 A-Z、0-9、F1-F24 或 VK 十六进制代码".into());}
                }
            }
        }
        Self::from_setting(i64::from(key.ok_or("需要一个主键")?)|(i64::from(modifiers)<<8)).map(Self::setting).ok_or("请选择带修饰键且不属于保留系统快捷键的组合".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_hotkey_roundtrip_preserves_source_encoding(){
        let value=Hotkey::parse("Ctrl+Alt+K").unwrap();
        assert_eq!(value,0x064b);
        assert_eq!(Hotkey::from_setting(value).unwrap().mod_flags(),3);
        assert_eq!(Hotkey::format(value),"Ctrl+Alt+K");
        assert_eq!(Hotkey::parse("").unwrap(),0);
        for reserved in ["VK5B","Win+E","Ctrl+VK1B","Ctrl+Shift+VK1B","Alt+F4","Alt+VK09","Ctrl+Alt+VK2E","A"]{assert!(Hotkey::parse(reserved).is_err(),"{reserved}");}
        assert_eq!(Hotkey::parse("Shift+F12").unwrap(),0x017b);
    }
    #[test]
    fn plain_left_and_right_tap_only_once() {
        for key in [LWIN, RWIN] {
            let mut state = WinTap::default();
            state.key_down(key, 20, false);
            state.key_down(key, 24, false);
            assert!(state.key_up(key, 200));
            assert!(!state.key_up(key, 210));
        }
    }
    #[test]
    fn shortcuts_are_not_taps() {
        // Win+E/R/D/L/X/Tab, plus Shift+Win+S and Ctrl+Win+arrow.
        for other in [0x45, 0x52, 0x44, 0x4c, 0x58, 0x09, 0x10, 0x11, 0x25, 0x2c] {
            let mut state = WinTap::default();
            state.key_down(LWIN, 1, false);
            state.key_down(other, 2, false);
            state.key_up(other, 3);
            assert!(!state.key_up(LWIN, 4));
        }
    }
    #[test]
    fn actual_multikey_sequences_then_standalone_tap() {
        // The hook must see Win+Shift+S (RustPin), Win+Ctrl+Left, and Win+E (Arke)
        // as chords, regardless of key release order.
        for chord in [vec![0x10,0x53], vec![0x11,0x25], vec![0x45]] {
            let mut state=WinTap::default();
            state.key_down(LWIN,1,false);
            for (i,key) in chord.iter().enumerate() { state.key_down(*key,2+i as u32,false); }
            for key in chord.iter().rev() { assert!(!state.key_up(*key,50)); }
            assert!(!state.key_up(LWIN,60));
            state.key_down(RWIN,70,false);
            assert!(state.key_up(RWIN,100));
        }
    }
    #[test]
    fn modifiers_or_other_keys_already_held() {
        let mut state = WinTap::default();
        state.key_down(LWIN, 1, true);
        assert!(!state.key_up(LWIN, 2));
        state.key_down(0x45, 3, false);
        state.key_down(LWIN, 4, false);
        state.key_up(0x45, 5);
        assert!(!state.key_up(LWIN, 6));
    }
    #[test]
    fn shift_win_never_consumes_snipping_or_other_chords(){
        for shift in [0x10,0xa0,0xa1]{
            let mut state=WinTap::default();
            state.key_down_with_shift(shift,1,false,false);
            state.key_down_with_shift(LWIN,2,false,true);
            assert_eq!(state.key_up_tap(LWIN,3),Some(Tap::Shift));
            assert!(state.key_up_tap(shift,4).is_none());
            state.key_down_with_shift(shift,5,false,false);
            state.key_down_with_shift(RWIN,6,false,true);
            state.key_down_with_shift(0x53,7,false,true);
            state.key_up_tap(0x53,8);
            assert!(state.key_up_tap(RWIN,9).is_none());
            state.key_up_tap(shift,10);
            state.key_down_with_shift(LWIN,11,false,false);
            state.key_down_with_shift(shift,12,false,false);
            assert!(state.key_up_tap(LWIN,13).is_none());
            state.key_up_tap(shift,14);
        }
    }
    #[test]
    fn shifted_gesture_requires_no_other_keys_and_shift_held_until_win_release(){
        let mut state=WinTap::default();
        state.key_down_with_shift(0xa0,1,false,false);
        state.key_down_with_shift(LWIN,2,false,true);
        state.key_up_tap(0xa0,3);
        assert!(state.key_up_tap(LWIN,4).is_none());
        state.key_down_with_shift(0xa0,5,false,false);
        state.key_down_with_shift(RWIN,6,true,true);
        assert!(state.key_up_tap(RWIN,7).is_none());
    }
    #[test]
    fn dual_win_and_long_press_fail_open() {
        let mut state = WinTap::default();
        state.key_down(LWIN, 1, false);
        state.key_down(RWIN, 2, false);
        assert!(!state.key_up(RWIN, 3));
        assert!(!state.key_up(LWIN, 4));
        state.key_down(LWIN, 5, false);
        assert!(!state.key_up(LWIN, MAX_TAP_MS + 6));
    }
    #[test]
    fn injected_input_or_mouse_activity_cancels_tap() {
        let mut state = WinTap::default();
        state.key_down(LWIN, 1, false);
        state.cancel();
        assert!(!state.key_up(LWIN, 2));
        state.key_down(LWIN, u32::MAX - 4, false);
        assert!(state.key_up(LWIN, 5)); // message time wraps
    }
}

/// Physical monitor geometry only. The caller moves RustStart's own popup;
/// the taskbar remains completely untouched.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Bounds {pub left:i32,pub top:i32,pub right:i32,pub bottom:i32}
pub fn menu_bounds(monitor:Bounds,work:Bounds,width:i32,height:i32,anchor:Option<(i32,i32)>)->Bounds{
    menu_bounds_with_offset(monitor,work,width,height,anchor,(0,0),true,false)
}
pub fn menu_bounds_with_offset(monitor:Bounds,work:Bounds,width:i32,height:i32,anchor:Option<(i32,i32)>,offset:(i32,i32),next_to_taskbar:bool,align_work_area:bool)->Bounds{
    let width=width.clamp(1,(work.right-work.left).max(1));
    let height=height.clamp(1,(work.bottom-work.top).max(1));
    let margin=if next_to_taskbar&&!align_work_area{12}else{0};
    let center_x=anchor.map_or(work.left+(work.right-work.left)/2,|(x,_)|x);
    let center_y=anchor.map_or(work.top+(work.bottom-work.top)/2,|(_,y)|y);
    let gaps=[work.left-monitor.left,work.top-monitor.top,monitor.right-work.right,monitor.bottom-work.bottom];
    let edge=(0..4).rev().max_by_key(|i|gaps[*i]).unwrap_or(3);
    let (x,y)=if gaps[edge]<=0 {(center_x-width/2,work.bottom-height-margin)}
    else{match edge{
        0=>(work.left+margin,center_y-height/2),
        1=>(center_x-width/2,work.top+margin),
        2=>(work.right-width-margin,center_y-height/2),
        _=>(center_x-width/2,work.bottom-height-margin),
    }};
    let left=x.saturating_add(offset.0).clamp(work.left,(work.right-width).max(work.left));
    let top=y.saturating_add(offset.1).clamp(work.top,(work.bottom-height).max(work.top));
    Bounds{left,top,right:left+width,bottom:top+height}
}
#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]fn offsets_cannot_place_menu_on_taskbar(){
        let monitor=Bounds{left:0,top:0,right:1920,bottom:1080};
        let work=Bounds{bottom:1032,..monitor};
        let placed=menu_bounds_with_offset(monitor,work,500,400,Some((900,1060)),(10000,10000),false,true);
        assert_eq!(placed,Bounds{left:1420,top:632,right:1920,bottom:1032});
    }
    #[test]fn start_button_anchors_without_moving_taskbar(){
        let monitor=Bounds{left:-1920,top:0,right:0,bottom:1080};
        let work=Bounds{bottom:1032,..monitor};
        assert_eq!(menu_bounds(monitor,work,750,640,Some((-1850,1050))),Bounds{left:-1920,top:380,right:-1170,bottom:1020});
        let work=Bounds{left:-1870,..monitor};
        assert_eq!(menu_bounds(monitor,work,500,400,Some((-1900,50))),Bounds{left:-1858,top:0,right:-1358,bottom:400});
        assert_eq!(menu_bounds(monitor,work,5000,3000,None),work);
    }
}
