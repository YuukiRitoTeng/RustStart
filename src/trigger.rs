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

#[cfg(test)]
mod tests {
    use super::*;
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
    let width=width.clamp(1,(work.right-work.left).max(1));
    let height=height.clamp(1,(work.bottom-work.top).max(1));
    let margin=12;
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
    let left=x.clamp(work.left,(work.right-width).max(work.left));
    let top=y.clamp(work.top,(work.bottom-height).max(work.top));
    Bounds{left,top,right:left+width,bottom:top+height}
}
#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]fn start_button_anchors_without_moving_taskbar(){
        let monitor=Bounds{left:-1920,top:0,right:0,bottom:1080};
        let work=Bounds{bottom:1032,..monitor};
        assert_eq!(menu_bounds(monitor,work,750,640,Some((-1850,1050))),Bounds{left:-1920,top:380,right:-1170,bottom:1020});
        let work=Bounds{left:-1870,..monitor};
        assert_eq!(menu_bounds(monitor,work,500,400,Some((-1900,50))),Bounds{left:-1858,top:0,right:-1358,bottom:400});
        assert_eq!(menu_bounds(monitor,work,5000,3000,None),work);
    }
}
