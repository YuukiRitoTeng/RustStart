use crate::platform::{self, Power};
use crate::hooks::{self, HookEvent, HookSession};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use gpui_kit::{component::input::{Input, InputEvent, InputState}, prelude::*, *};
use ruststart::{Entry, Kind, Preferences, load_preferences, save_preferences, search};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page { Pinned, All, Recent }
struct Menu {
    query: Entity<InputState>,
    catalog: Vec<Entry>,
    files: Vec<Entry>,
    prefs: Preferences,
    page: Page,
    loading: bool,
    indexing: bool,
    warning: Option<String>,
    error: Option<String>,
    can_save: bool,
    power: Option<Power>,
    hook: Option<HookSession>,
    hook_status: Option<String>,
    _subscriptions: Vec<Subscription>,
}

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, selected: bool, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    div().id(id).flex_none().px_3().py_2().rounded_md().cursor_pointer()
        .bg(rgb(if selected { 0x34566b } else { 0x293743 }))
        .hover(|e| e.bg(rgb(0x3b5365))).child(label).on_click(f)
}
fn app_icon(entry: &Entry) -> AnyElement {
    if let Some(path) = &entry.icon { return img(path.clone()).size(px(42.)).into_any_element(); }
    let ch = match entry.kind { Kind::App => entry.name.chars().next().unwrap_or('?').to_string(), Kind::Setting => "⚙".into(), Kind::File => "▤".into() };
    div().size(px(42.)).rounded_lg().bg(rgb(0x3b596b)).flex().items_center().justify_center().text_xl().child(ch).into_any_element()
}

impl Menu {
    fn new(window: &mut Window, cx: &mut Context<Self>, replace_start: bool) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("搜索应用、文件和设置"));
        let subscription = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            match event {
                InputEvent::Change => { this.error = None; cx.notify(); }
                InputEvent::PressEnter { .. } => {
                    let q = this.query.read(cx).value().to_string();
                    if !q.trim().is_empty() {
                        if let Some(entry) = this.results(&q).first().cloned() { this.open(&entry.target, false, cx); }
                    }
                }
                _ => {}
            }
        });
        let (prefs, error, can_save) = match load_preferences() { Ok(p) => (p, None, true), Err(e) => (Preferences::default(), Some(format!("无法读取配置（原文件未修改）：{e}")), false) };
        let app_task = cx.background_spawn(async { platform::discover() });
        cx.spawn(async move |this, cx| {
            let (entries, warning) = app_task.await;
            let _ = this.update(cx, |this, cx| {
                let seed = !this.prefs.initialized && !entries.is_empty();
                this.prefs.seed(&entries);
                this.catalog = entries;
                this.warning = warning;
                this.loading = false;
                if seed { this.persist(); }
                cx.notify();
            });
        }).detach();
        let file_task = cx.background_spawn(async { platform::discover_files() });
        cx.spawn(async move |this, cx| {
            let files = file_task.await;
            let _ = this.update(cx, |this,cx| { this.files=files; this.indexing=false; cx.notify(); });
        }).detach();
        // Start only after the GPUI native window is available. A plain launch is still a preview.
        let (hook, hook_status) = if replace_start {
            let hwnd = HasWindowHandle::window_handle(&*window).ok().and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
                _ => None,
            });
            match hwnd.ok_or_else(|| "无法取得 RustStart 窗口句柄；保留原生开始菜单".to_string()).and_then(HookSession::start) {
                Ok((session, events)) => {
                    cx.spawn_in(window, async move |this, cx| {
                        while let Ok(event) = events.recv().await {
                            if this.update_in(cx, |menu, window, cx| menu.on_hook_event(event, window, cx)).is_err() { break; }
                        }
                    }).detach();
                    (Some(session), Some("正在初始化开始菜单接管…".into()))
                }
                Err(e) => (None, Some(e)),
            }
        } else { (None, None) };
        Self { query, catalog: Vec::new(), files: Vec::new(), prefs, page: Page::Pinned, loading: true, indexing: true, warning: None, error, can_save, power: None, hook, hook_status, _subscriptions: vec![subscription] }
    }
    fn on_hook_event(&mut self, event: HookEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HookEvent::Ready => self.hook_status=Some("测试接管已启用 · 退出即可恢复".into()),
            HookEvent::Failed(message) => { self.hook_status=Some(message); self.hook.take(); }
            HookEvent::Warning(message) => self.hook_status=Some(message),
            HookEvent::Dismiss => { if let Some(hook)=&self.hook { hook.dismiss(); } self.power=None; }
            HookEvent::Toggle(anchor) => {
                if let Some(hook)=self.hook.as_ref().filter(|h| h.active()) {
                    if hooks::toggle_own_window(hook.hwnd(), anchor) {
                        self.page=Page::Pinned;
                        self.power=None;
                        // GPUI retains the native window identity and search focus.
                        window.activate_window();
                        self.query.update(cx, |state,cx| { state.set_value("",window,cx); state.focus(window,cx); });
                    }
                }
            }
        }
        cx.notify();
    }
    fn persist(&mut self) {
        if self.can_save { if let Err(e) = save_preferences(&self.prefs) { self.error = Some(format!("无法保存配置：{e}")); } }
    }
    fn open(&mut self, target: &str, admin: bool, cx: &mut Context<Self>) {
        match platform::launch(target, admin) { Ok(()) => { self.prefs.record_launch(target); self.error = None; self.persist(); if let Some(hook)=&self.hook { hook.dismiss(); } }, Err(e) => self.error=Some(e) }; cx.notify();
    }
    fn results(&self, q: &str) -> Vec<Entry> {
        let mut results: Vec<Entry> = search(&self.catalog, q).into_iter().take(100).cloned().collect();
        results.extend(search(&self.files,q).into_iter().take(100).cloned()); results
    }
    fn tile(&self, entry: &Entry, pos: usize, cx: &mut Context<Self>) -> AnyElement {
        let target = entry.target.clone(); let pin_id = target.clone(); let left_id = target.clone(); let right_id = target.clone(); let admin_id = target.clone();
        let pinned = self.prefs.pinned.contains(&target);
        let is_app = entry.kind == Kind::App;
        let label = entry.name.clone();
        let icon = app_icon(entry);
        let tile = div().w(px(132.)).min_h(px(114.)).rounded_lg().bg(rgba(0x293a46c9)).p_2().flex().flex_col().gap_1()
            .child(div().id(SharedString::from(format!("launch-{pos}"))).flex().flex_col().items_center().justify_center().gap_2().w_full().h(px(82.)).rounded_md().cursor_pointer().hover(|e| e.bg(rgb(0x344c5c))).child(icon).child(div().text_sm().max_w_full().overflow_hidden().child(label)).on_click(cx.listener(move |this, _, _, cx| this.open(&target, false,cx))))
            .child(div().flex().items_center().justify_between().gap_1()
                .child(button(format!("pin-{pos}"), if pinned { "取消固定" } else { "固定" }, pinned, cx.listener(move |this: &mut Menu, _, _, cx| {this.prefs.toggle_pin(&pin_id);this.persist();cx.notify();})))
                .when(self.page == Page::Pinned && pinned, |e| e.child(div().flex().gap_1()
                    .child(div().id(SharedString::from(format!("left-{pos}"))).cursor_pointer().child("←").on_click(cx.listener(move |this: &mut Menu,_,_,cx| {this.prefs.move_pin(&left_id,-1);this.persist();cx.notify();})))
                    .child(div().id(SharedString::from(format!("right-{pos}"))).cursor_pointer().child("→").on_click(cx.listener(move |this: &mut Menu,_,_,cx| {this.prefs.move_pin(&right_id,1);this.persist();cx.notify();}))))));
        tile.when(is_app, |e| e.child(div().id(SharedString::from(format!("admin-{pos}"))).text_xs().text_color(rgb(0x9db6c9)).cursor_pointer().child("以管理员身份运行").on_click(cx.listener(move |this: &mut Menu,_,_,cx| this.open(&admin_id,true,cx))))).into_any_element()
    }
}
impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let entries: Vec<Entry> = if searching { self.results(&query) } else { match self.page {
            Page::Pinned => self.prefs.resolve(&self.prefs.pinned, &self.catalog).into_iter().cloned().chain(self.prefs.resolve(&self.prefs.pinned,&self.files).into_iter().cloned()).collect(),
            Page::All => self.catalog.iter().filter(|e| e.kind == Kind::App).cloned().collect(),
            Page::Recent => self.prefs.resolve(&self.prefs.recent,&self.catalog).into_iter().cloned().chain(self.prefs.resolve(&self.prefs.recent,&self.files).into_iter().cloned()).collect(),
        }};
        let heading = if searching { "搜索结果" } else { match self.page { Page::Pinned=>"已固定", Page::All=>"全部应用", Page::Recent=>"最近启动" } };
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "当前用户".into());
        let tiles = entries.iter().enumerate().map(|(i,e)| self.tile(e,i,cx)).collect::<Vec<_>>();
        let mut side = div().w(px(132.)).flex_none().flex().flex_col().gap_2().p_2();
        for (page,label) in [(Page::Pinned,"已固定"),(Page::All,"全部应用"),(Page::Recent,"最近启动")] {
            side = side.child(button(format!("nav-{label}"),label,!searching && self.page == page,cx.listener(move |this: &mut Menu,_,window,cx| { this.page=page; this.query.update(cx, |state,cx| state.set_value("",window,cx));cx.notify(); })));
        }
        side=side.child(div().mt_auto().text_xs().text_color(rgb(0xa7b8c3)).child(if self.indexing { "正在索引文件…" } else { "文件索引已就绪" }));
        let mut content=div().flex_1().min_w(px(0.)).h_full().flex().flex_col().gap_3().child(div().text_xl().child(heading)).child(div().text_sm().text_color(rgb(0x99b2c3)).child(format!("{} 项", entries.len())));
        if self.loading { content=content.child("正在读取系统应用目录…"); }
        else if entries.is_empty() { content=content.child(if searching { "没有找到匹配的项目" } else { "暂无项目，可以到全部应用中固定应用" }); }
        content=content.child(div().id("app-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().child(div().flex().flex_wrap().gap_2().children(tiles)));
        let mut shell=div().size_full().flex().flex_col().p_4().gap_3().bg(rgba(0x182731ec)).text_color(rgb(0xeaf2f7))
            .child(div().flex().items_center().justify_between().child(div().text_xl().child("RustStart")).child(button("exit",if self.hook.is_some() { "退出接管" } else { "关闭" },false,cx.listener(|this: &mut Menu,_,_,cx| { this.hook.take(); cx.quit(); }))))
            .child(Input::new(&self.query))
            .child(div().flex_1().min_h(px(0.)).flex().gap_3().child(side).child(content));
        if let Some(message) = self.hook_status.as_ref() { shell=shell.child(div().text_sm().text_color(rgb(0xa7b8c3)).child(message.clone())); }
        if let Some(message) = self.warning.as_ref() { shell=shell.child(div().text_sm().text_color(rgb(0xfbbf7b)).child(message.clone())); }
        if let Some(message) = self.error.as_ref() { shell=shell.child(div().text_sm().text_color(rgb(0xfca5a5)).child(message.clone())); }
        let mut footer = div().border_t_1().border_color(rgb(0x425565)).pt_3().flex().items_center().justify_between().child(div().child(user));
        let powers = [Power::Lock,Power::Sleep,Power::SignOut,Power::Restart,Power::Shutdown];
        let mut row = div().flex().gap_2();
        for power in powers { row=row.child(button(format!("power-{}",power.label()),power.label(),self.power==Some(power),cx.listener(move |this: &mut Menu,_,_,cx| {this.power=Some(power);cx.notify();}))); }
        footer=footer.child(row); shell=shell.child(footer);
        if let Some(power) = self.power {
            shell=shell.child(div().p_3().bg(rgb(0x4a342c)).rounded_md().flex().items_center().justify_between()
                .child(format!("确认{}？",power.label())).child(div().flex().gap_2().child(button("cancel-power","取消",false,cx.listener(|this: &mut Menu,_,_,cx| {this.power=None;cx.notify();})))
                .child(button("confirm-power","确认",true,cx.listener(move |this: &mut Menu,_,_,cx| {this.power=None; if let Err(e)=power.execute(){this.error=Some(e);} cx.notify(); })))));
        }
        shell
    }
}
pub fn run(replace_start: bool) {
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let mut options = WindowOptions { window_bounds: Some(WindowBounds::centered(None,size(px(850.),px(650.)),cx)), window_background: WindowBackgroundAppearance::Blurred, ..Default::default() };
        if replace_start { options.kind = WindowKind::PopUp; options.titlebar = None; options.is_movable = false; }
        gpui_kit::open_window(options, cx, move |window,cx| cx.new(|cx| Menu::new(window,cx,replace_start))).detach_and_log_err(cx);
    });
}
