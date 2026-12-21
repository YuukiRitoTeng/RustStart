//! Opt-in Start entry integration. The hook thread never calls UI Automation or
//! GPUI; the UIA thread only reads accessibility state. No Explorer mutation,
//! DLL injection, registry change, taskbar region, or taskbar window styling.
use async_channel::{Receiver, Sender};
use ruststart::trigger::{LWIN, RWIN, WinTap, Tap, Hotkey, Bounds, menu_bounds_with_offset};
use ruststart::openshell::runtime_settings::RuntimeSettings;
use std::{cell::RefCell, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering}}, thread, time::{Duration, Instant}};
use windows::{core::{BOOL,w}, Win32::{Foundation::*, Graphics::Gdi::*, System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::{CreateMutexW, GetCurrentThreadId}}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const INJECTED_MARK: usize = 0x5253_5452;
// A recent exact accessibility hit is required for a mouse replacement.
const HIT_TTL: Duration = Duration::from_millis(250);

#[derive(Debug)]
pub enum HookEvent { Ready, Failed(String), Warning(String), Toggle(Option<(i32,i32)>), Trigger(Trigger,u32), NativeHotkey(u8), Dismiss, Instance(InstanceAction) }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum InstanceAction { Toggle=1, Open=2, Settings=3, Reload=4, Exit=5 }
const INSTANCE_MSG:u32=WM_APP+0x521;
const RECONFIGURE_HOTKEYS:u32=WM_APP+0x522;
fn instance_class()->windows::core::PCWSTR{w!("RustStart.Instance.Commands.v1")}
pub fn instance_running()->bool{
    unsafe{FindWindowExW(Some(HWND_MESSAGE),None,instance_class(),windows::core::PCWSTR::null())}.is_ok()
}
pub fn signal_instance(action:InstanceAction)->bool{
    let Ok(hwnd)=(unsafe{FindWindowExW(Some(HWND_MESSAGE),None,instance_class(),windows::core::PCWSTR::null())})else{return false;};
    unsafe{PostMessageW(Some(hwnd),INSTANCE_MSG,WPARAM(action as usize),LPARAM(0))}.is_ok()
}
unsafe extern "system" fn instance_proc(hwnd:HWND,message:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    if message==INSTANCE_MSG&&lp.0==0{
        let action=match wp.0{1=>InstanceAction::Toggle,2=>InstanceAction::Open,3=>InstanceAction::Settings,4=>InstanceAction::Reload,5=>InstanceAction::Exit,_=>return LRESULT(0)};
        STATE.with(|slot|{if let Ok(state)=slot.try_borrow(){if let Some(state)=state.as_ref().filter(|s|live(s)){let _=state.events.try_send(HookEvent::Instance(action));}}});
        return LRESULT(0);
    }
    unsafe{DefWindowProcW(hwnd,message,wp,lp)}
}
struct InstanceEndpoint{hwnd:HWND,instance:HINSTANCE}
impl InstanceEndpoint{
    fn start()->Result<Self,String>{
        let instance:HINSTANCE=unsafe{GetModuleHandleW(None)}.map_err(|e|e.to_string())?.into();
        let class=WNDCLASSW{lpfnWndProc:Some(instance_proc),hInstance:instance,lpszClassName:instance_class(),..Default::default()};
        if unsafe{RegisterClassW(&class)}==0{return Err("无法注册单实例命令入口".into());}
        match unsafe{CreateWindowExW(WINDOW_EX_STYLE(0),instance_class(),windows::core::PCWSTR::null(),WINDOW_STYLE(0),0,0,0,0,Some(HWND_MESSAGE),None,Some(instance),None)}{
            Ok(hwnd)=>Ok(Self{hwnd,instance}),
            Err(e)=>{unsafe{let _=UnregisterClassW(instance_class(),Some(instance));}Err(e.to_string())}
        }
    }
}
impl Drop for InstanceEndpoint{
    fn drop(&mut self){unsafe{let _=DestroyWindow(self.hwnd);let _=UnregisterClassW(instance_class(),Some(self.instance));}}
}
#[derive(Clone, Copy)]
struct StartHit { taskbar: usize, taskbar_bounds: RECT, start_bounds: RECT, sampled: POINT, observed: Instant }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Trigger{Win=0,ShiftWin=1,Click=2,ShiftClick=3,Middle=4,Hover=5}
impl Trigger{
    pub fn setting(self)->&'static str{match self{Self::Win=>"WinKey",Self::ShiftWin=>"ShiftWin",Self::Click=>"MouseClick",Self::ShiftClick=>"ShiftClick",Self::Middle=>"MiddleClick",Self::Hover=>"Hover"}}
    pub fn command(self)->&'static str{match self{Self::Win=>"WinKeyCommand",Self::ShiftWin=>"ShiftWinCommand",Self::Click=>"MouseClickCommand",Self::ShiftClick=>"ShiftClickCommand",Self::Middle=>"MiddleClickCommand",Self::Hover=>"HoverCommand"}}
    fn default_mode(self)->i64{match self{Self::Win|Self::Click=>1,Self::ShiftWin|Self::ShiftClick=>2,Self::Middle|Self::Hover=>0}}
    fn should_capture(self,mode:u32)->bool{
        // Both opens conflicting shell surfaces on current Windows. Fail
        // open for unknown/legacy modes. Middle=0 means leave native alone.
        match mode{
            0=>!matches!(self,Self::Middle|Self::Hover),1|3=>true,2=>matches!(self,Self::Middle|Self::Hover),5=>self==Self::Win,_=>false,
        }
    }
}
fn trigger_config(settings:&RuntimeSettings)->u32{
    [Trigger::Win,Trigger::ShiftWin,Trigger::Click,Trigger::ShiftClick,Trigger::Middle,Trigger::Hover].into_iter().fold(0,|bits,t|{
        let mode=settings.integer(t.setting(),t.default_mode());
        let mode=if (0..=5).contains(&mode){mode as u32}else{2};
        bits|(mode<<(t as u32*3))
    })
}
struct Captured{hit:StartHit,trigger:Trigger,mode:u32}
struct Shared { active: AtomicBool, stopping: AtomicBool, accessibility:AtomicBool, triggers:AtomicU32, hotkeys:AtomicU32, hover_delay:AtomicU32, thread_id: AtomicU32, menu: usize, popups:Arc<Mutex<Vec<usize>>>, hits: Mutex<Vec<StartHit>> }
impl Shared{fn mode(&self,trigger:Trigger)->u32{(self.triggers.load(Ordering::Acquire)>>(trigger as u32*3))&7}}
struct State { shared: Arc<Shared>, events: Sender<HookEvent>, key: WinTap, captured: Option<Captured> }
fn send_trigger(state:&State,trigger:Trigger,mode:u32,anchor:Option<(i32,i32)>){
    match mode{0=>{},1=>{let _=state.events.try_send(HookEvent::Toggle(anchor));},_=>{let _=state.events.try_send(HookEvent::Trigger(trigger,mode));}}
}
thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

pub struct HookSession { shared: Arc<Shared>, mutex: HANDLE }
impl HookSession {
    pub fn start(menu: HWND,settings:&RuntimeSettings) -> Result<(Self, Receiver<HookEvent>), String> {
        if menu.0.is_null() || !unsafe { IsWindow(Some(menu)) }.as_bool() { return Err("开始菜单窗口尚未就绪，保留原生开始菜单".into()); }
        // Session-local, and only for replacement mode. A second preview is harmless.
        let mutex = unsafe { CreateMutexW(None, false, w!("Local\\RustStart.StartIntegration.v1")) }.map_err(|e| e.to_string())?;
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(mutex) };
            return Err("已有 RustStart 接管进程；本窗口仅预览".into());
        }
        let (tx, rx) = async_channel::unbounded();
        let shared = Arc::new(Shared { active: AtomicBool::new(false), stopping: AtomicBool::new(false), accessibility:AtomicBool::new(settings.boolean("EnableAccessibility",true)), triggers:AtomicU32::new(trigger_config(settings)), hotkeys:AtomicU32::new(hotkey_config(settings)), hover_delay:AtomicU32::new(settings.integer("StartHoverDelay",1000).clamp(100,10000)as u32), thread_id: AtomicU32::new(0), menu: menu.0 as usize, popups:Arc::new(Mutex::new(Vec::new())), hits: Mutex::new(Vec::new()) });
        let hook_shared = shared.clone(); let hook_tx = tx.clone();
        if let Err(e) = thread::Builder::new().name("ruststart-input".into()).spawn(move || hook_worker(hook_shared, hook_tx)) {
            let _ = unsafe { CloseHandle(mutex) };
            return Err(format!("无法启动接管线程：{e}"));
        }
        let uia_shared = shared.clone(); let uia_tx = tx.clone();
        if let Err(e) = thread::Builder::new().name("ruststart-uia".into()).spawn(move || uia_worker(uia_shared, uia_tx)) {
            let _ = tx.try_send(HookEvent::Warning(format!("无法识别开始按钮，点击时使用原生菜单：{e}")));
        }
        Ok((Self { shared, mutex }, rx))
    }
    pub fn configure(&self,settings:&RuntimeSettings) {
        self.shared.accessibility.store(settings.boolean("EnableAccessibility",true),Ordering::Release);
        self.shared.triggers.store(trigger_config(settings),Ordering::Release);
        let next=hotkey_config(settings);
        if self.shared.hotkeys.swap(next,Ordering::AcqRel)!=next{
            let id=self.shared.thread_id.load(Ordering::Acquire);
            if id!=0{let _=unsafe{PostThreadMessageW(id,RECONFIGURE_HOTKEYS,WPARAM(0),LPARAM(0))};}
        }
        self.shared.hover_delay.store(settings.integer("StartHoverDelay",1000).clamp(100,10000)as u32,Ordering::Release);
    }
    pub fn active(&self) -> bool { self.shared.active.load(Ordering::Acquire) }
    pub fn hwnd(&self) -> HWND { HWND(self.shared.menu as *mut _) }
    pub fn popup_registry(&self)->Arc<Mutex<Vec<usize>>>{self.shared.popups.clone()}
    pub fn dismiss(&self) {
        if let Ok(popups)=self.shared.popups.lock(){
            for handle in popups.iter(){unsafe{let _=ShowWindow(HWND(*handle as *mut _),SW_HIDE);}}
        }
        if self.shared.accessibility.load(Ordering::Acquire)&&unsafe{IsWindowVisible(self.hwnd())}.as_bool(){popup_event(self.hwnd(),false);}
        unsafe { let _ = ShowWindow(self.hwnd(), SW_HIDE); }
    }
}
impl Drop for HookSession {
    fn drop(&mut self) {
        // Disable synchronously even if the hook loop has not yet received WM_QUIT.
        self.shared.active.store(false, Ordering::Release);
        self.shared.stopping.store(true, Ordering::Release);
        let id = self.shared.thread_id.load(Ordering::Acquire);
        if id != 0 { let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) }; }
        let _ = unsafe { CloseHandle(self.mutex) };
    }
}
fn hotkey_config(settings:&RuntimeSettings)->u32{
    ["CSMHotkey","WSMHotkey"].into_iter().enumerate().fold(0,|bits,(i,key)|{
        let value=Hotkey::from_setting(settings.integer(key,0)).map_or(0,|h|h.setting()as u32);
        bits|(value<<(i*16))
    })
}
const HOTKEY_IDS:[i32;2]=[0x5351,0x5352];
#[derive(Default)]
struct RegisteredHotkeys{values:[Option<Hotkey>;2]}
impl RegisteredHotkeys{
    fn configure(&mut self,config:u32,events:&Sender<HookEvent>){
        let wanted=[Hotkey::from_setting(i64::from(config&0xffff)),Hotkey::from_setting(i64::from(config>>16))];
        for (i,id) in HOTKEY_IDS.into_iter().enumerate(){
            if wanted[i]!=self.values[i]&&self.values[i].take().is_some(){let _=unsafe{UnregisterHotKey(None,id)};}
        }
        for (i,id) in HOTKEY_IDS.into_iter().enumerate(){
            if self.values[i]==wanted[i]{continue;}
            if let Some(key)=wanted[i]{
                let flags=HOT_KEY_MODIFIERS(key.mod_flags())|MOD_NOREPEAT;
                match unsafe{RegisterHotKey(None,id,flags,u32::from(key.vk))}{
                    Ok(())=>self.values[i]=Some(key),
                    Err(e)=>{let _=events.try_send(HookEvent::Warning(format!("开始菜单自定义快捷键 {} 注册失败，保留原程序：{e}",Hotkey::format(key.setting()))));}
                }
            }
        }
    }
    fn on_message(&self,msg:&MSG,shared:&Shared,events:&Sender<HookEvent>){
        let Some(i)=HOTKEY_IDS.iter().position(|id|*id as usize==msg.wParam.0)else{return;};
        let Some(key)=self.values[i]else{return;};
        let configured=(shared.hotkeys.load(Ordering::Acquire)>>(i*16))&0xffff;
        let data=msg.lParam.0 as u32;
        if configured!=key.setting()as u32||data>>16!=u32::from(key.vk)||(data&0xf)!=key.mod_flags(){return;}
        let event=if i==0{HookEvent::Toggle(None)}else{HookEvent::NativeHotkey(key.vk)};
        let _=events.try_send(event);
    }
}
impl Drop for RegisteredHotkeys{
    fn drop(&mut self){for (i,id) in HOTKEY_IDS.into_iter().enumerate(){if self.values[i].is_some(){let _=unsafe{UnregisterHotKey(None,id)};}}}
}
struct Hook(HHOOK);
impl Drop for Hook { fn drop(&mut self) { let _ = unsafe { UnhookWindowsHookEx(self.0) }; } }
fn hook_worker(shared: Arc<Shared>, tx: Sender<HookEvent>) {
    let mut msg = MSG::default();
    // Ensure the thread message queue exists before advertising its ID.
    unsafe { let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); }
    shared.thread_id.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    if shared.stopping.load(Ordering::Acquire) { return; }
    let result = (|| -> Result<(Hook, Hook), String> {
        let module = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
        let instance: HINSTANCE = module.into();
        let keyboard = Hook(unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(instance), 0) }.map_err(|e| format!("键盘接管安装失败：{e}"))?);
        let mouse = Hook(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(instance), 0) }.map_err(|e| format!("鼠标接管安装失败：{e}"))?);
        Ok((keyboard,mouse))
    })();
    let (_keyboard, _mouse) = match result {
        Ok(pair) => pair,
        Err(error) => { let _ = tx.try_send(HookEvent::Failed(error)); return; }
    };
    STATE.with(|slot| *slot.borrow_mut() = Some(State { shared: shared.clone(), events: tx.clone(), key: WinTap::default(), captured: None }));
    let _endpoint=match InstanceEndpoint::start(){Ok(endpoint)=>Some(endpoint),Err(e)=>{let _=tx.try_send(HookEvent::Warning(e));None}};
    if !shared.stopping.load(Ordering::Acquire) {
        shared.active.store(true, Ordering::Release);
        let _ = tx.try_send(HookEvent::Ready);
        let mut hotkeys=RegisteredHotkeys::default();
        hotkeys.configure(shared.hotkeys.load(Ordering::Acquire),&tx);
        while !shared.stopping.load(Ordering::Acquire) {
            let result = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
            if result <= 0 { break; }
            if msg.hwnd.0.is_null()&&msg.message==RECONFIGURE_HOTKEYS{
                hotkeys.configure(shared.hotkeys.load(Ordering::Acquire),&tx);continue;
            }
            if msg.hwnd.0.is_null()&&msg.message==WM_HOTKEY{
                hotkeys.on_message(&msg,&shared,&tx);continue;
            }
            unsafe { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
    }
    shared.active.store(false, Ordering::Release);
    STATE.with(|slot| *slot.borrow_mut() = None);
    shared.thread_id.store(0, Ordering::Release);
    if !shared.stopping.load(Ordering::Acquire) { let _ = tx.try_send(HookEvent::Failed("接管线程退出，已恢复原生开始菜单".into())); }
}

fn ctrl_alt_down()->bool{[VK_CONTROL,VK_MENU].iter().any(|vk|unsafe{GetAsyncKeyState(vk.0 as i32)}<0)}
fn shift_down()->bool{(unsafe{GetAsyncKeyState(VK_SHIFT.0 as i32)})<0}
fn modifier_down()->bool{ctrl_alt_down()||shift_down()}
fn win_down()->bool{[VK_LWIN,VK_RWIN].iter().any(|vk|unsafe{GetAsyncKeyState(vk.0 as i32)}<0)}
fn extra_win_down(vk: u32) -> bool {
    let other = if vk == LWIN { VK_RWIN } else { VK_LWIN };
    (unsafe { GetAsyncKeyState(other.0 as i32) }) < 0
}
fn menu_hwnd(shared: &Shared) -> HWND { HWND(shared.menu as *mut _) }
fn live(state: &State) -> bool {
    state.shared.active.load(Ordering::Acquire) && !state.shared.stopping.load(Ordering::Acquire) && !state.events.is_closed() && unsafe { IsWindow(Some(menu_hwnd(&state.shared))) }.as_bool()
}
fn input(vk: u16, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up { flags |= KEYEVENTF_KEYUP; }
    if extended { flags |= KEYEVENTF_EXTENDEDKEY; }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: INJECTED_MARK } } }
}
fn replace_release(vk: u32) -> bool {
    // Preserve the original Win-down and every other physical transition. For
    // an isolated tap only, place an unassigned no-op key before the equivalent
    // Win-up. Suppress the physical up only if the whole sequence was accepted.
    // SendInput can be blocked by integrity levels: always fail open then.
    let events = [input(0xe8, false, false), input(0xe8, true, false), input(vk as u16, true, true)];
    let size = std::mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&events, size) };
    if sent == 1 { unsafe { let _ = SendInput(&[input(0xe8, true, false)], size); } }
    sent == events.len() as u32
}
unsafe extern "system" fn keyboard_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 && lp.0 != 0 {
        // SAFETY: Windows provides a KBDLLHOOKSTRUCT for HC_ACTION.
        let event = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let consumed = STATE.with(|slot| {
            let Ok(mut slot) = slot.try_borrow_mut() else { return false; };
            let Some(state) = slot.as_mut() else { return false; };
            if !live(state) { return false; }
            if event.dwExtraInfo == INJECTED_MARK { return false; }
            if event.flags.0 & LLKHF_INJECTED.0 != 0 { state.key.cancel(); return false; }
            match wp.0 as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let vk = event.vkCode;
                    state.key.key_down_with_shift(vk,event.time,matches!(vk,LWIN|RWIN)&&(ctrl_alt_down()||extra_win_down(vk)),shift_down());
                    // Esc belongs to GPUI, so it can close a context menu or
                    // submenu first. Every physical key transition is forwarded.
                    false
                }
                WM_KEYUP | WM_SYSKEYUP => {
                    let vk = event.vkCode;
                    let Some(tap)=state.key.key_up_tap(vk,event.time)else{return false;};
                    let trigger=if tap==Tap::Shift{Trigger::ShiftWin}else{Trigger::Win};
                    let mode=state.shared.mode(trigger);
                    if trigger.should_capture(mode)&&!ctrl_alt_down()&&shift_down()==(tap==Tap::Shift)&&!extra_win_down(vk)&&replace_release(vk){
                        send_trigger(state,trigger,mode,None);true
                    }else{false}
                }
                _ => false,
            }
        });
        if consumed { return LRESULT(1); }
    }
    unsafe { CallNextHookEx(None,code,wp,lp) }
}

fn contains(r: RECT, p: POINT) -> bool { p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }
fn rect(hwnd: HWND) -> Option<RECT> { let mut r = RECT::default(); unsafe { GetWindowRect(hwnd,&mut r) }.ok()?; if r.right > r.left && r.bottom > r.top { Some(r) } else { None } }
fn in_menu_group(shared:&Shared,pt:POINT)->bool{
    if rect(menu_hwnd(shared)).is_some_and(|r|contains(r,pt)){return true;}
    // A contended registry must not close a valid popup.
    let Ok(popups)=shared.popups.try_lock()else{return true;};
    popups.iter().copied().any(|h|{
        let hwnd=HWND(h as *mut _);
        unsafe{IsWindowVisible(hwnd)}.as_bool()&&rect(hwnd).is_some_and(|r|contains(r,pt))
    })
}
fn is_taskbar(hwnd:HWND)->bool{
    if hwnd.0.is_null(){return false;}
    let mut class=[0u16;64];let n=unsafe{GetClassNameW(hwnd,&mut class)};
    n>0&&matches!(String::from_utf16_lossy(&class[..n as usize]).as_str(),"Shell_TrayWnd"|"Shell_SecondaryTrayWnd")
}
fn taskbar_at(pt: POINT) -> Option<HWND> {
    let hit=unsafe{WindowFromPoint(pt)};if hit.0.is_null(){return None;}
    let root=unsafe{GetAncestor(hit,GA_ROOT)};
    is_taskbar(root).then_some(root)
}
fn hit_geometry_valid(h: StartHit, pt: POINT) -> bool {
    contains(h.start_bounds, pt) && taskbar_at(pt).is_some_and(|window| window.0 as usize == h.taskbar && rect(window) == Some(h.taskbar_bounds))
}
fn recent_start(shared: &Shared, pt: POINT) -> Option<StartHit> {
    let guard=shared.hits.try_lock().ok()?;
    let hit=guard.iter().copied().find(|h|h.observed.elapsed()<=HIT_TTL&&contains(h.start_bounds,pt))?;
    drop(guard);
    hit_geometry_valid(hit,pt).then_some(hit)
}
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 && lp.0 != 0 {
        // SAFETY: Windows provides an MSLLHOOKSTRUCT for HC_ACTION.
        let event = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        let consumed = STATE.with(|slot| {
            let Ok(mut slot) = slot.try_borrow_mut() else { return false; };
            let Some(state) = slot.as_mut() else { return false; };
            let msg = wp.0 as u32;
            if event.flags & 1 != 0 { state.key.cancel(); return false; } // LLMHF_INJECTED
            if matches!(msg,WM_LBUTTONUP|WM_MBUTTONUP){
                let matching=state.captured.as_ref().is_some_and(|c|(c.trigger==Trigger::Middle)==(msg==WM_MBUTTONUP));
                if matching{
                    let captured=state.captured.take().unwrap();
                    let correct_shift=shift_down()==(captured.trigger==Trigger::ShiftClick);
                    if live(state)&&!ctrl_alt_down()&&!win_down()&&correct_shift&&hit_geometry_valid(captured.hit,event.pt){
                        send_trigger(state,captured.trigger,captured.mode,Some((event.pt.x,event.pt.y)));
                    }
                    return true; // match the previously consumed down
                }
                return false;
            }
            if !live(state) { return false; }
            if matches!(msg, WM_LBUTTONDOWN|WM_RBUTTONDOWN|WM_MBUTTONDOWN|WM_XBUTTONDOWN|WM_MOUSEWHEEL|WM_MOUSEHWHEEL) { state.key.cancel(); }
            if matches!(msg,WM_LBUTTONDOWN|WM_MBUTTONDOWN)&&state.captured.is_none()&&!ctrl_alt_down()&&!win_down(){
                let trigger=if msg==WM_MBUTTONDOWN{Trigger::Middle}else if shift_down(){Trigger::ShiftClick}else{Trigger::Click};
                let mode=state.shared.mode(trigger);
                if !(trigger==Trigger::Middle&&shift_down())&&trigger.should_capture(mode){
                    if let Some(hit)=recent_start(&state.shared,event.pt){state.captured=Some(Captured{hit,trigger,mode});return true;}
                }
            }
            if matches!(msg,WM_LBUTTONDOWN|WM_RBUTTONDOWN|WM_MBUTTONDOWN|WM_XBUTTONDOWN) && unsafe { IsWindowVisible(menu_hwnd(&state.shared)) }.as_bool() && !in_menu_group(&state.shared,event.pt) {
                let _ = state.events.try_send(HookEvent::Dismiss);
            }
            false
        });
        if consumed { return LRESULT(1); }
    }
    unsafe { CallNextHookEx(None,code,wp,lp) }
}

fn uia_hit_at(uia:&IUIAutomation,pt:POINT)->Option<StartHit>{
    let observed=Instant::now();
    let tray = taskbar_at(pt)?; let bounds = rect(tray)?;
    let mut item = unsafe { uia.ElementFromPoint(pt) }.ok()?;
    let walker = unsafe { uia.RawViewWalker() }.ok()?;
    // A point may resolve to the button's icon/text child. Never guess a button
    // from its location, localised text, pixel colour or neighbouring controls.
    for _ in 0..5 {
        if unsafe { item.CurrentAutomationId() }.ok().is_some_and(|id| id.to_string() == "StartButton") {
            let start = unsafe { item.CurrentBoundingRectangle() }.ok()?;
            if contains(start,pt) && start.left >= bounds.left && start.top >= bounds.top && start.right <= bounds.right && start.bottom <= bounds.bottom && observed.elapsed() <= HIT_TTL {
                return Some(StartHit { taskbar: tray.0 as usize, taskbar_bounds: bounds, start_bounds: start, sampled: pt, observed });
            }
            return None;
        }
        item = unsafe { walker.GetParentElement(&item) }.ok()?;
    }
    None
}
fn uia_hit(uia:&IUIAutomation)->Option<StartHit>{
    let mut point=POINT::default();unsafe{GetCursorPos(&mut point)}.ok()?;
    uia_hit_at(uia,point)
}
fn taskbars()->Vec<HWND>{
    unsafe extern "system" fn visit(hwnd:HWND,lp:LPARAM)->BOOL{
        if is_taskbar(hwnd)&&unsafe{IsWindowVisible(hwnd)}.as_bool(){
            // The synchronous EnumWindows call owns this Vec until it returns.
            unsafe{(&mut *(lp.0 as *mut Vec<HWND>)).push(hwnd);}
        }
        BOOL(1)
    }
    let mut bars=Vec::new();
    let _=unsafe{EnumWindows(Some(visit),LPARAM((&mut bars as *mut Vec<HWND>)as isize))};
    bars
}
/// Prewarm exact StartButton rectangles even before the cursor enters a
/// taskbar, so a fast click is not dependent on polling cursor movement.
/// No arbitrary rectangle is accepted: its center must also pass the
/// existing point/ancestor validation against the same taskbar.
fn prewarm_start_hits(uia:&IUIAutomation,condition:&IUIAutomationCondition,elements:&mut std::collections::HashMap<usize,IUIAutomationElement>)->Vec<StartHit>{
    let mut hits=Vec::new();
    let bars=taskbars();
    elements.retain(|key,_|bars.iter().any(|bar|bar.0 as usize==*key));
    for bar in bars{
        let key=bar.0 as usize;
        let item=if let Some(item)=elements.get(&key){item.clone()}else{
            let Some(root)=unsafe{uia.ElementFromHandle(bar)}.ok()else{continue;};
            let Some(item)=unsafe{root.FindFirst(TreeScope_Descendants,condition)}.ok()else{continue;};
            elements.insert(key,item.clone());item
        };
        let Some(bounds)=unsafe{item.CurrentBoundingRectangle()}.ok()else{elements.remove(&key);continue;};
        if bounds.left>=bounds.right||bounds.top>=bounds.bottom{continue;}
        let center=POINT{x:bounds.left+(bounds.right-bounds.left)/2,y:bounds.top+(bounds.bottom-bounds.top)/2};
        if let Some(hit)=uia_hit_at(uia,center).filter(|hit|hit.taskbar==key&&hit.start_bounds==bounds){hits.push(hit);}else{elements.remove(&key);}
    }
    hits
}
fn uia_worker(shared: Arc<Shared>, tx: Sender<HookEvent>) {
    // UI Automation requires its own COM MTA. No COM calls from either hook.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() { let _ = tx.try_send(HookEvent::Warning("UI Automation 无法初始化；原生开始按钮保留".into())); return; }
    {
        let uia: windows::core::Result<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER) };
        match uia {
            Ok(uia) => {
            let condition=unsafe{uia.CreatePropertyCondition(UIA_AutomationIdPropertyId,&windows::Win32::System::Variant::VARIANT::from("StartButton"))}.ok();
            let mut elements=std::collections::HashMap::new();
            let mut hover:Option<(usize,RECT,u32,Instant,bool)>=None;
            while !shared.stopping.load(Ordering::Acquire) {
                let active=shared.active.load(Ordering::Acquire);
                let sampled=if active{uia_hit(&uia)}else{None};
                // Publish the direct hit first; an unresponsive secondary UIA
                // provider cannot hold the input hook's mutex during a read.
                if let Ok(mut hits)=shared.hits.lock(){
                    hits.retain(|h|active&&h.observed.elapsed()<=HIT_TTL);
                    if let Some(sample)=sampled{hits.retain(|h|h.taskbar!=sample.taskbar);hits.insert(0,sample);}
                }
                if active{
                    if let Some(condition)=&condition{
                        let mut cached=prewarm_start_hits(&uia,condition,&mut elements);
                        if let Some(sample)=sampled.filter(|h|h.observed.elapsed()<=HIT_TTL){
                            cached.retain(|h|h.taskbar!=sample.taskbar);cached.insert(0,sample);
                        }
                        if let Ok(mut hits)=shared.hits.lock(){*hits=cached;}
                    }
                }
                let mode=shared.mode(Trigger::Hover);
                if mode==0||mode>3{hover=None;}
                else if let Some(sample)=sampled{
                    if !hover.as_ref().is_some_and(|(bar,bounds,m,_,_)|*bar==sample.taskbar&&*bounds==sample.start_bounds&&*m==mode){
                        hover=Some((sample.taskbar,sample.start_bounds,mode,Instant::now(),false));
                    }
                    if let Some((_,_,_,started,fired))=&mut hover{
                        if modifier_down()||win_down()||[VK_LBUTTON,VK_RBUTTON,VK_MBUTTON].iter().any(|vk|unsafe{GetAsyncKeyState(vk.0 as i32)}<0){*fired=true;}
                        if !*fired&&started.elapsed()>=Duration::from_millis(u64::from(shared.hover_delay.load(Ordering::Acquire))){
                            *fired=true;
                            // Entering an already-open menu must never toggle it shut.
                            if !unsafe{IsWindowVisible(menu_hwnd(&shared))}.as_bool(){
                                let event=if mode==1{HookEvent::Toggle(Some((sample.sampled.x,sample.sampled.y)))}else{HookEvent::Trigger(Trigger::Hover,mode)};
                                let _=tx.try_send(event);
                            }
                        }
                    }
                }else{hover=None;}
                thread::sleep(Duration::from_millis(100));
            }
            },
            Err(e) => { let _ = tx.try_send(HookEvent::Warning(format!("UI Automation 不可用，点击使用原生开始菜单：{e}"))); }
        }
    }
    unsafe { CoUninitialize(); }
}

/// Source menu popup accessibility notification, always scoped to an owned
/// RustStart window. Never notify the taskbar's HWND.
pub fn popup_event(hwnd:HWND,open:bool){
    if unsafe{IsWindow(Some(hwnd))}.as_bool(){
        // EVENT_SYSTEM_MENUPOPUPSTART / MENUPOPUPEND, OBJID_CLIENT, CHILDID_SELF.
        unsafe{NotifyWinEvent(if open{0x0006}else{0x0007},hwnd,-4,0);}
    }
}
/// Operates only on the RustStart HWND, never on any taskbar window.
pub fn toggle_own_window(hwnd: HWND, anchor: Option<(i32,i32)>,settings:&RuntimeSettings,size:(i32,i32)) -> bool {
    let accessibility=settings.boolean("EnableAccessibility",true);
    own_menu_shadow(hwnd,settings.boolean("MenuShadow",true));
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() { return false; }
    if unsafe { IsWindowVisible(hwnd) }.as_bool() { if accessibility{popup_event(hwnd,false);}unsafe { let _ = ShowWindow(hwnd, SW_HIDE); } return false; }
    let monitor = match anchor { Some((x,y)) => unsafe { MonitorFromPoint(POINT{x,y},MONITOR_DEFAULTTONEAREST) }, None => unsafe { MonitorFromWindow(GetForegroundWindow(),MONITOR_DEFAULTTONEAREST) } };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(monitor,&mut info) }.as_bool() {
        if rect(hwnd).is_some() {
            let as_bounds=|r:RECT|Bounds{left:r.left,top:r.top,right:r.right,bottom:r.bottom};
            let offset=(settings.integer("HorizontalMenuOffset",0).clamp(-10000,10000) as i32,settings.integer("VerticalMenuOffset",0).clamp(-10000,10000) as i32);
            let placement=menu_bounds_with_offset(as_bounds(info.rcMonitor),as_bounds(info.rcWork),size.0,size.1,anchor,offset,settings.boolean("ShowNextToTaskbar",true),settings.boolean("AlignToWorkArea",false));
            let _ = unsafe { SetWindowPos(hwnd,None,placement.left,placement.top,placement.right-placement.left,placement.bottom-placement.top,SWP_NOZORDER|SWP_NOACTIVATE) };
        }
    }
    unsafe { let _ = ShowWindow(hwnd, SW_SHOW); }
    if accessibility{popup_event(hwnd,true);}
    true
}

/// Open-Shell sets the menu window class drop-shadow flag. Restrict the
/// operation to a window owned by RustStart; no taskbar/style changes.
pub fn own_menu_shadow(hwnd:HWND,enabled:bool){
    let mut pid=0;
    unsafe{GetWindowThreadProcessId(hwnd,Some(&mut pid));}
    if pid!=std::process::id(){return;}
    let style=unsafe{GetClassLongW(hwnd,GCL_STYLE)};
    let flags=if enabled{style|CS_DROPSHADOW.0}else{style&!CS_DROPSHADOW.0};
    if style!=flags{unsafe{SetClassLongW(hwnd,GCL_STYLE,flags as i32);}}
}
/// OLE handoff is only permitted when a held drag actually leaves all of
/// this process's menu windows. No capture or input injection is performed.
pub fn cursor_outside_owned_menu()->bool{
    let mut pt=POINT::default();
    if unsafe{GetCursorPos(&mut pt)}.is_err(){return false;}
    let hwnd=unsafe{WindowFromPoint(pt)};
    if hwnd.0.is_null(){return true;}
    let mut pid=0;
    unsafe{GetWindowThreadProcessId(hwnd,Some(&mut pid));}
    pid!=std::process::id()
}
pub fn left_button_down()->bool{(unsafe{GetAsyncKeyState(VK_LBUTTON.0 as i32)})<0}
/// Read the OS's MenuShowDelay without changing system settings.
pub fn system_menu_delay()->u32{
    let mut delay=400u32;
    unsafe{let _=SystemParametersInfoW(SPI_GETMENUSHOWDELAY,0,Some((&mut delay as *mut u32).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));}
    delay
}
pub fn menu_animation(settings:&RuntimeSettings,submenu:bool)->Option<ruststart::openshell::menu_behavior::Animation>{
    use ruststart::openshell::menu_behavior::{self,AnimationKind};
    let mut enabled=BOOL(0);let mut fade=BOOL(0);
    unsafe{
        let _=SystemParametersInfoW(SPI_GETMENUANIMATION,0,Some((&mut enabled as *mut BOOL).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let _=SystemParametersInfoW(SPI_GETMENUFADE,0,Some((&mut fade as *mut BOOL).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    // Respect the system's reduced-motion preference even for explicit modes.
    if !enabled.as_bool(){return None;}
    let random=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).is_ok_and(|t|t.subsec_nanos()%2==0);
    menu_behavior::animation(settings,submenu,Some(if fade.as_bool(){AnimationKind::Fade}else{AnimationKind::Slide}),random)
}
/// Explicit user fallback: inject only a marked left Win tap. Our own hook
/// bypasses these events and it never changes global keyboard configuration.
pub fn hotkey_released(vk:u8)->bool{!modifier_down()&&!win_down()&&(unsafe{GetAsyncKeyState(i32::from(vk))})>=0}
pub fn native_start()->bool{
    if modifier_down()||(unsafe{GetAsyncKeyState(VK_LWIN.0 as i32)})<0||(unsafe{GetAsyncKeyState(VK_RWIN.0 as i32)})<0{return false;}
    let events=[input(LWIN as u16,false,true),input(LWIN as u16,true,true)];
    let size=std::mem::size_of::<INPUT>()as i32;
    let sent=unsafe{SendInput(&events,size)};
    if sent==1{let _=unsafe{SendInput(&[input(LWIN as u16,true,true)],size)};}
    sent==2
}

#[cfg(test)]
mod instance_tests{
    use super::*;
    #[test]
    fn no_custom_hotkeys_are_registered_by_default(){
        assert_eq!(hotkey_config(&RuntimeSettings::default()),0);
        let mut settings=RuntimeSettings::default();
        use ruststart::openshell::runtime_settings::SettingValue;
        settings.set("CSMHotkey",SettingValue::Int(0x064b)).unwrap();
        settings.set("WSMHotkey",SettingValue::Int(0x025b)).unwrap();
        assert_eq!(hotkey_config(&settings),0x064b);
    }
    #[test]
    fn default_triggers_do_not_change_shift_middle_or_other_shortcuts(){
        let settings=RuntimeSettings::default();let bits=trigger_config(&settings);
        for trigger in [Trigger::Win,Trigger::ShiftWin,Trigger::Click,Trigger::ShiftClick,Trigger::Middle,Trigger::Hover]{
            let mode=(bits>>(trigger as u32*3))&7;
            assert_eq!(trigger.should_capture(mode),matches!(trigger,Trigger::Win|Trigger::Click));
        }
        assert!(Trigger::Win.should_capture(0));assert!(!Trigger::Win.should_capture(2));
        assert!(Trigger::ShiftWin.should_capture(1));assert!(!Trigger::ShiftWin.should_capture(4));
    }
    #[test]
    fn message_only_endpoint_reuses_current_instance(){
        let endpoint=InstanceEndpoint::start().unwrap();
        assert!(instance_running());
        assert!(signal_instance(InstanceAction::Settings));
        let mut msg=MSG::default();
        assert!(unsafe{PeekMessageW(&mut msg,Some(endpoint.hwnd),INSTANCE_MSG,INSTANCE_MSG,PM_REMOVE)}.as_bool());
        assert_eq!(msg.wParam.0,InstanceAction::Settings as usize);
        drop(endpoint);
        assert!(!instance_running());
    }
}
