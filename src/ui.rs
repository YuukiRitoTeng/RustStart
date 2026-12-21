//! GPUI Start menu driven by the migrated Open-Shell model. Native taskbar
//! windows are never restyled or reparented.
use crate::{hooks::{self,HookEvent,HookSession,InstanceAction,Trigger},platform,shell_port::{self,Catalog,Node,JumpEntry,JumpKind,JumpEdit}};
use gpui_kit::{component::input::{Input,InputEvent,InputState},base::input::{Textarea,TextareaState},prelude::*,*};
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use ruststart::{Entry,Kind};
use ruststart::openshell::{
    commands::{self,MenuAction,PowerCommand},custom_menu::{MenuItem,ItemKind,MenuStyle},
    runtime_settings::{self,RuntimeSettings,SettingValue},menu_behavior,diagnostics,search_match,settings_backup,navigation::{self,Direction},search_groups::{self,Category},
};
use std::{cell::RefCell,collections::{HashMap,HashSet},sync::{Arc,atomic::{AtomicU64,Ordering}},time::{Duration,Instant}};
use windows::Win32::Foundation::HWND;
mod cascade;
mod icons;

#[derive(Clone)]
enum Page {
    Home, Programs, Apps, Recent, Folder(String,Vec<Node>,Vec<MenuItem>,bool), Commands(String,Vec<MenuItem>),
    Settings, Rename(Node,Entity<InputState>), CreateItem(std::path::PathBuf,Entity<InputState>,Option<Entity<InputState>>), Recycle(Node), EditSetting(String,String,Entity<InputState>), Backup(Entity<InputState>), Customize(String,Entity<TextareaState>), Jumps(String,Vec<(String,Vec<JumpEntry>)>),
}
impl Page {
    fn title(&self)->String{match self{
        Self::Home=>"开始".into(),Self::Programs=>"全部程序".into(),Self::Apps=>"全部应用".into(),
        Self::Recent=>"最近使用".into(),Self::Folder(s,_,_,_)|Self::Commands(s,_)|Self::Jumps(s,_)=>s.clone(),Self::Settings=>"开始菜单设置".into(),Self::Rename(_,_)=>"重命名".into(),Self::CreateItem(_,_,target)=>if target.is_some(){"新建快捷方式".into()}else{"新建文件夹".into()},Self::Recycle(_)=>"删除项目".into(),Self::EditSetting(_,title,_)=>title.clone(),Self::Backup(_)=>"设置备份与恢复".into(),Self::Customize(key,_)=>if key.starts_with("SkinOptions"){"皮肤选项".into()}else{"自定义菜单".into()},
    }}
}
#[derive(Clone)]
struct DragItem { node:Node, pinned:bool }
#[derive(Clone)]
struct PendingDrop{paths:Vec<std::path::PathBuf>,destination:std::path::PathBuf}
struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self,_:&mut Window,_:&mut Context<Self>)->impl IntoElement{
        div().px_3().py_2().rounded_md().bg(rgb(0x31535d)).text_color(rgb(0xf2fbfa)).child(self.0.clone())
    }
}
#[derive(Clone)]
enum RowAction { Node(Node,bool), Command(MenuItem), Search(Entry), Jump(JumpEntry) }
impl RowAction {
    fn label(&self,settings:&RuntimeSettings)->String {
        match self {Self::Node(n,_)=>n.name().into(),Self::Command(i)=>settings.item_label(i),Self::Search(e)=>e.name.clone(),Self::Jump(e)=>e.label.clone()}
    }
}
#[derive(Clone)]
struct RowFocus {
    id:String, column:usize, focus:FocusHandle, anchor:ScrollAnchor, action:RowAction,
}
struct MenuItemEdit{row:ruststart::openshell::menu_editor::Row,fields:Vec<Entity<InputState>>}
struct Menu {
    search:Entity<InputState>,
    menu_focus:FocusHandle,
    scroll:ScrollHandle,
    scroll_epoch:u64,
    rows:RefCell<Vec<RowFocus>>,
    row_handles:RefCell<HashMap<String,(FocusHandle,ScrollAnchor)>>,
    settings:RuntimeSettings,
    theme:ruststart::openshell::skin::Theme,
    skin_dpi:u32,
    skin_image:crate::skin_port::BitmapCache,
    icon_queue:icons::IconQueue,
    glass_state:Option<bool>,
    animation:Option<(Instant,menu_behavior::Animation)>,
    hover_tip:Option<String>,
    save_allowed:bool,
    catalog:Catalog,
    page:Page,
    navigation:Vec<Page>,
    popups:Vec<cascade::PopupRecord>,
    popup_epoch:u64,
    root_hover:Option<String>,
    root_hover_epoch:u64,
    tree_ticket:u64,
    tree_children:HashMap<String,(u64,Option<Vec<Node>>)>,
    context:Option<(Node,bool)>,
    root_context:bool,
    settings_tab:&'static str,
    settings_all:bool,
    settings_query:Entity<InputState>,
    settings_dialog:bool,
    settings_old_rect:Option<windows::Win32::Foundation::RECT>,
    settings_snapshot:Option<RuntimeSettings>,
    menu_item_edit:Option<MenuItemEdit>,
    menu_raw_visible:bool,
    context_expanded:Option<String>,
    jump_context:Option<JumpEntry>,
    pending_drop:Option<PendingDrop>,
    native_dragging:bool,
    native_drag_generation:u64,
    confirmation:Option<PowerCommand>,
    indexed:Vec<Entry>,
    path_results:Vec<Entry>,
    search_warning:Option<String>,
    search_ticket:Arc<AtomicU64>,
    autocomplete_cache:shell_port::AutocompleteCache,
    autocomplete_preview:Option<String>,
    folder_ticket:u64,
    catalog_ticket:u64,
    last_refresh:Option<Instant>,
    loading:bool,
    searching:bool,
    selected:usize,
    search_expanded:Option<Category>,
    search_view_rows:usize,
    search_hint:String,
    error:Option<String>,
    backup_notice:Option<String>,
    update_status:Option<String>,
    update_available:Option<ruststart::openshell::update::Available>,
    update_checking:bool,
    windows_updates_checking:bool,
    hook:Option<HookSession>,
    initial_action:Option<InstanceAction>,
    _watch:Option<crate::catalog_watch::Watch>,
    refresh_pending:bool,
    hook_status:Option<String>,
    subscriptions:Vec<Subscription>,
}
fn control(id:impl Into<SharedString>,label:impl Into<SharedString>,active:bool,click:impl Fn(&ClickEvent,&mut Window,&mut App)+'static)->impl IntoElement{
    let label:SharedString=label.into();
    let id:SharedString=id.into();
    div().id(id).focusable().tab_index(0).tab_stop(true).role(Role::Button).aria_label(label.clone()).focus(|s|s.bg(rgba(0x527a85cc))).px_3().py_2().rounded_md().cursor_pointer()
        .bg(rgba(if active{0x426d76cc}else{0x283c4966})).text_color(rgb(0xf4f4f4))
        .hover(|s|s.bg(rgba(0x426d7699))).child(label).on_click(click)
}
fn settings_control(id:impl Into<SharedString>,label:impl Into<SharedString>,active:bool,click:impl Fn(&ClickEvent,&mut Window,&mut App)+'static)->impl IntoElement{
    let label:SharedString=label.into();
    let id:SharedString=id.into();
    div().id(id).focusable().tab_index(0).tab_stop(true).role(Role::Button).aria_label(label.clone())
        .px_2().py_1().border_1().border_color(rgb(if active{0x1876c5}else{0xa0a0a0})).bg(rgb(if active{0xd6ecff}else{0xf0f0f0})).text_color(rgb(0x202020))
        .cursor_pointer().focus(|d|d.border_color(rgb(0x1876c5))).hover(|d|d.bg(rgb(0xe1effb))).child(label).on_click(click)
}
const SETTINGS_TABS:&[(&str,&str)]=&[
    ("MenuStyleGroup","开始菜单样式"),("Basic","基本设置"),("Controls","控制"),("SpecialItems","特殊项目"),("MainMenu","主菜单"),
    ("GeneralBehavior","常规行为"),("SearchBoxSettings","搜索框"),("Look","菜单外观"),("Skin","皮肤"),
    ("Metro","Windows 现代界面"),("CustomMenu","自定义开始菜单"),("WindowsMenu","Windows 菜单"),
    ("AllProgramsSkin","全部程序皮肤"),("ContextMenu","右键菜单"),("Sounds","声音"),("Language","语言"),
];
fn source_group(group:&str)->&str{match group{"Skin7"=>"Skin","CustomMenu1"|"CustomMenu2"|"CustomMenu7"=>"CustomMenu",s=>s}}
fn icon(node:&Node,size:f32,queue:&icons::IconQueue)->AnyElement{
    if let Some(path)=queue.path(node) {return img(path).size(px(size)).into_any_element();}
    div().size(px(size)).rounded_md().bg(rgba(0x52727b99)).flex().items_center().justify_center()
        .child(if node.folder(){"▰".into()}else{node.name().chars().next().unwrap_or('?').to_string()}).into_any_element()
}
fn scroll_step(scroll:&ScrollHandle,down:bool,speed:i64)->bool{
    let offset=scroll.offset();let max=scroll.max_offset();
    let delta=px(34.*speed.clamp(1,20)as f32/6.);
    let next=if down{(offset.y-delta).max(-max.y)}else{(offset.y+delta).min(px(0.))};
    if offset.y==next{return false;}
    scroll.set_offset(point(offset.x,next));true
}
fn show_programs_for_style(settings:&RuntimeSettings)->bool{settings.style()!=MenuStyle::Win7||settings.integer("ProgramsStyle",1)!=2}
fn power_label(p:PowerCommand)->&'static str{
    use PowerCommand::*;
    match p{Lock=>"锁定",Sleep=>"睡眠",Hibernate=>"休眠",LogOff=>"注销",Restart=>"重启",Shutdown=>"关机",
        RestartNoUpdate=>"重启（不安装更新）",ShutdownNoUpdate=>"关机（不安装更新）",SwitchUser=>"切换用户",Disconnect=>"断开连接",MonitorOff=>"关闭显示器",ShutdownDialog=>"关机选项"}
}
fn power_action_label(settings:&RuntimeSettings,power:PowerCommand)->String{
    let label=if shell_port::updates_available(settings){match power{
        PowerCommand::Shutdown=>"更新并关机",PowerCommand::Restart=>"更新并重启",_=>power_label(power)
    }}else{power_label(power)};
    settings.ui_text(label)
}


impl Menu{
    fn new(window:&mut Window,cx:&mut Context<Self>,replace:bool,initial_action:Option<InstanceAction>)->Self{
        let search=cx.new(|cx|InputState::new(window,cx).placeholder("搜索程序、文件或设置"));
        let settings_query=cx.new(|cx|InputState::new(window,cx).placeholder("搜索设置"));
        let settings_sub=cx.subscribe_in(&settings_query,window,|_,_,_:&InputEvent,_,cx|cx.notify());
        let sub=cx.subscribe_in(&search,window,|this,_,event:&InputEvent,_,cx|{
            match event{
                InputEvent::Change=>{
                    let value=this.search.read(cx).value().to_string();
                    if this.autocomplete_preview.as_deref()==Some(value.as_str()){cx.notify();return;}
                    this.autocomplete_preview=None;this.close_popups_from(0,cx);this.selected=0;this.search_expanded=None;this.context=None;this.start_search(cx);
                }
                InputEvent::PressEnter{..}=>{
                    let query=this.search.read(cx).value().to_string();
                    if !query.trim().is_empty(){
                        if let Some(entry)=this.results(cx).get(this.selected).cloned(){this.launch(&entry.target,None,false,cx);}
                    }
                }
                _=>{}
            }
        });
        let (mut settings,save_allowed,error)=match runtime_settings::load(){
            Ok(s)=>(s,true,None),Err(e)=>(RuntimeSettings::default(),false,Some(format!("设置读取失败，保留原文件：{e}"))),
        };
        let translation_error=settings.refresh_translations().err().map(|e|format!("翻译读取失败：{e}"));
        let (hook,hook_status)=if replace&&save_allowed{
            let hwnd=HasWindowHandle::window_handle(&*window).ok().and_then(|handle|match handle.as_raw(){RawWindowHandle::Win32(h)=>Some(HWND(h.hwnd.get() as *mut _)),_=>None});
            match hwnd.ok_or("无法取得窗口句柄".to_string()).and_then(|hwnd|HookSession::start(hwnd,&settings)){
                Ok((session,events))=>{
                    cx.spawn_in(window,async move|this,cx|{
                        while let Ok(event)=events.recv().await{
                            if this.update_in(cx,|this,window,cx|this.on_hook(event,window,cx)).is_err(){break;}
                        }
                    }).detach();
                    (Some(session),Some("正在初始化开始菜单接管".into()))
                }
                Err(e)=>(None,Some(e))
            }
        }else{(None,None)};
        let skin_dpi=(window.scale_factor()*96.).round()as u32;
        let (theme,skin_error)=match crate::skin_port::load(&settings,skin_dpi){Ok(theme)=>(theme,None),Err(e)=>(Default::default(),Some(e))};
        let mut this=Self{search,menu_focus:cx.focus_handle(),scroll:ScrollHandle::new(),scroll_epoch:0,rows:RefCell::new(Vec::new()),row_handles:RefCell::new(HashMap::new()),settings,theme,skin_dpi,skin_image:Default::default(),icon_queue:Default::default(),glass_state:None,animation:None,hover_tip:None,save_allowed,catalog:Catalog::default(),page:Page::Home,navigation:Vec::new(),popups:Vec::new(),popup_epoch:0,root_hover:None,root_hover_epoch:0,tree_ticket:0,tree_children:HashMap::new(),
            context:None,root_context:false,settings_tab:"MenuStyleGroup",settings_all:false,settings_query,settings_dialog:false,settings_old_rect:None,settings_snapshot:None,menu_item_edit:None,menu_raw_visible:false,context_expanded:None,jump_context:None,pending_drop:None,native_dragging:false,native_drag_generation:0,confirmation:None,indexed:Vec::new(),path_results:Vec::new(),search_warning:None,search_ticket:Arc::new(AtomicU64::new(0)),autocomplete_cache:Default::default(),autocomplete_preview:None,
            folder_ticket:0,catalog_ticket:0,last_refresh:None,loading:true,searching:false,selected:0,search_expanded:None,search_view_rows:12,search_hint:"搜索程序、文件或设置".into(),error:error.or(skin_error).or(translation_error),backup_notice:None,update_status:None,update_available:None,update_checking:false,windows_updates_checking:false,hook,initial_action,_watch:None,refresh_pending:false,hook_status,subscriptions:vec![sub,settings_sub]};
        this.restart_watch(cx);this.refresh(cx);this.check_windows_updates(cx);
        if this.settings.boolean("Update",true){this.check_updates(false,cx);}
        if this.settings.integer("SearchBox",1)==1&&this.settings.boolean("SearchSelect",true){this.search.update(cx,|state,cx|state.focus(window,cx));}else{this.menu_focus.focus(window,cx);}
        this
    }
    fn on_hook(&mut self,event:HookEvent,window:&mut Window,cx:&mut Context<Self>){
        match event{
            HookEvent::Ready=>{
                diagnostics::event(self.settings.log_categories,diagnostics::OPEN,"hook_ready",1);
                self.hook_status=None;
                if let Some(h)=&self.hook{h.dismiss();}
                if let Some(action)=self.initial_action.take(){self.instance_action(action,window,cx);}
            }
            HookEvent::Instance(action)=>self.instance_action(action,window,cx),
            HookEvent::Failed(e)=>{self.hook_status=Some(e);self.hook.take();}
            HookEvent::Warning(e)=>self.hook_status=Some(e),
            HookEvent::Dismiss=>{if self.settings_dialog{return;}diagnostics::event(self.settings.log_categories,diagnostics::OPEN,"dismiss",1);self.close_popups_from(0,cx);self.context=None;self.root_context=false;self.jump_context=None;self.pending_drop=None;self.confirmation=None;if let Some(h)=&self.hook{h.dismiss();}},
            HookEvent::NativeHotkey(vk)=>{
                self.close_popups_from(0,cx);
                if let Some(h)=&self.hook{h.dismiss();}
                // WM_HOTKEY arrives at key-down; do not synthesize a Windows
                // tap while the user's modifiers are still physically held.
                let executor=cx.background_executor().clone();
                cx.spawn_in(window,async move|this,cx|{
                    for _ in 0..40{
                        if hooks::hotkey_released(vk){
                            let _=this.update_in(cx,|this,_,cx|{
                                if this.hook.as_ref().is_some_and(HookSession::active)&&!hooks::native_start(){this.error=Some("系统开始菜单未能唤起".into());cx.notify();}
                            });return;
                        }
                        executor.timer(Duration::from_millis(50)).await;
                    }
                }).detach();
            }
            HookEvent::Trigger(trigger,mode)=>{
                self.close_popups_from(0,cx);
                if let Some(h)=&self.hook{h.dismiss();}
                let result=match mode{
                    2=>if hooks::native_start(){Ok(())}else{Err("系统开始菜单未能唤起".into())},
                    3=>shell_port::execute_command(&self.settings.text(trigger.command()).unwrap_or_default()),
                    5=>shell_port::toggle_desktop(),
                    _=>Ok(()),
                };
                if let Err(e)=result{self.error=Some(e.clone());crate::lifecycle::report(&e);}
            }
            HookEvent::Toggle(anchor)=>{
                if self.settings_dialog{window.activate_window();return;}
                self.close_popups_from(0,cx);
                if let Some(h)=self.hook.as_ref().filter(|h|h.active()){
                    let (width,height)=menu_behavior::root_size(&self.settings,self.theme.font_size.unwrap_or(12.));
                    let scale=window.scale_factor().max(0.1);
                    if hooks::toggle_own_window(h.hwnd(),anchor,&self.settings,((width as f32*scale).round() as i32,(height as f32*scale).round() as i32)){
                        self.animation=hooks::menu_animation(&self.settings,false).map(|a|(Instant::now(),a));
                        self.hover_tip=None;
                        crate::menu_sound::play(&self.settings,"SoundMain");
                        diagnostics::event(self.settings.log_categories,diagnostics::OPEN,"open",1);
                        self.update_theme();self.check_windows_updates(cx);
                        self.page=if self.settings.style()==MenuStyle::Win7&&self.settings.integer("ProgramsStyle",1)==1&&self.settings.boolean("OpenPrograms",false){Page::Programs}else{Page::Home};self.navigation.clear();self.tree_children.clear();self.context=None;self.root_context=false;self.jump_context=None;self.pending_drop=None;self.confirmation=None;
                        self.search.update(cx,|state,cx|{state.set_value("",window,cx);});
                        if self.settings.integer("SearchBox",1)==1&&self.settings.boolean("SearchSelect",true){self.search.update(cx,|state,cx|state.focus(window,cx));}else{self.menu_focus.focus(window,cx);}
                        self.scroll.set_offset(point(px(0.),px(0.)));
                        window.activate_window();
                        if !self.loading && self.last_refresh.is_none_or(|t|t.elapsed()>Duration::from_secs(30)){self.refresh(cx);}
                    }
                }
            }
        }
        cx.notify();
    }
    fn instance_action(&mut self,action:InstanceAction,window:&mut Window,cx:&mut Context<Self>){
        match action{
            InstanceAction::Toggle=>self.on_hook(HookEvent::Toggle(None),window,cx),
            InstanceAction::Open|InstanceAction::Settings=>{
                if let Some(h)=self.hook.as_ref().filter(|h|h.active()){
                    if !unsafe{windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h.hwnd())}.as_bool(){self.on_hook(HookEvent::Toggle(None),window,cx);}
                    else{window.activate_window();}
                }
                if action==InstanceAction::Settings&&self.settings.boolean("EnableSettings",true){
                    if self.settings_snapshot.is_none(){self.settings_snapshot=Some(self.settings.clone());}
                    self.page=Page::Settings;self.navigation.clear();self.tree_children.clear();self.context=None;self.root_context=false;self.jump_context=None;self.pending_drop=None;self.confirmation=None;
                    self.search.update(cx,|state,cx|state.set_value("",window,cx));self.menu_focus.focus(window,cx);
                }
            }
            InstanceAction::Reload=>{
                match runtime_settings::load(){
                    Ok(settings)=>{self.settings=settings;self.save_allowed=true;self.update_theme();
                        if let Some(h)=&self.hook{h.configure(&self.settings);}
                        self.restart_watch(cx);self.refresh(cx);
                    }
                    Err(e)=>{self.error=Some(e.to_string());self.save_allowed=false;}
                }
            }
            InstanceAction::Exit=>{self.close_popups_from(0,cx);self.hook.take();cx.quit();}
        }
        cx.notify();
    }
    fn update_theme(&mut self){
        if let Err(e)=self.settings.refresh_translations(){self.error=Some(format!("翻译读取失败：{e}"));}
        match crate::skin_port::load(&self.settings,self.skin_dpi){Ok(theme)=>self.theme=theme,Err(e)=>{self.theme=Default::default();if self.settings.boolean("ReportSkinErrors",false){self.error=Some(format!("皮肤读取失败：{e}"));}}}
    }
    fn check_updates(&mut self,manual:bool,cx:&mut Context<Self>){
        if self.update_checking{return;}
        self.update_checking=true;
        if manual{self.update_status=Some("正在检查版本…".into());}
        let task=cx.background_spawn(async move{crate::update_port::latest()});
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                this.update_checking=false;
                match result{
                    Ok(Some(update))=>{this.update_status=Some(format!("有新版本 {}",update.tag));this.update_available=Some(update);}
                    Ok(None)=>{this.update_available=None;if manual{this.update_status=Some("当前没有更高正式版本".into());}},
                    Err(e)=>if manual{this.update_status=Some(format!("检查更新失败：{e}"));},
                }
                cx.notify();
            });
        }).detach();cx.notify();
    }
    fn install_update(&mut self,cx:&mut Context<Self>){
        if self.update_checking{return;}
        let Some(update)=self.update_available.clone().filter(|u|u.installable)else{return;};
        self.update_checking=true;self.update_status=Some("正在下载正式版本，安装程序将验证 SHA-256 并保留回退版本…".into());
        let task=cx.background_spawn(async move{crate::update_port::install(update)});
        cx.spawn(async move|this,cx|{
            let result=task.await;let _=this.update(cx,|this,cx|{
                this.update_checking=false;
                this.update_status=Some(match result{Ok(())=>"安装程序已启动，完成后将重启 RustStart".into(),Err(e)=>format!("更新失败：{e}")});
                cx.notify();
            });
        }).detach();cx.notify();
    }
    fn restart_watch(&mut self,cx:&mut Context<Self>){
        self._watch.take();
        match crate::catalog_watch::Watch::start(self.settings.clone()){
            Ok((watch,events))=>{
                self._watch=Some(watch);
                cx.spawn(async move|this,cx|{
                    while events.recv().await.is_ok(){
                        if this.update(cx,|this,cx|{if this.loading{this.refresh_pending=true;}else{this.refresh(cx);}}).is_err(){break;}
                    }
                }).detach();
            }
            Err(e)=>self.error=Some(e),
        }
    }
    fn persist(&mut self){
        if self.save_allowed{if let Err(e)=runtime_settings::save(&self.settings){self.error=Some(e.to_string());}}
    }
    fn check_windows_updates(&mut self,cx:&mut Context<Self>){
        if self.windows_updates_checking||!self.settings.boolean("CheckWinUpdates",true){return;}
        self.windows_updates_checking=true;
        let task=cx.background_spawn(async{shell_port::refresh_windows_update_status();});
        cx.spawn(async move|this,cx|{
            task.await;let _=this.update(cx,|this,cx|{this.windows_updates_checking=false;cx.notify();});
        }).detach();
    }
    fn refresh(&mut self,cx:&mut Context<Self>){
        // Each request has a generation; an older result never overwrites a newer configuration.
        self.catalog_ticket=self.catalog_ticket.wrapping_add(1);let ticket=self.catalog_ticket;let settings=self.settings.clone();
        self.loading=true;self.last_refresh=Some(Instant::now());
        let task=cx.background_spawn(async move{shell_port::discover(settings)});
        cx.spawn(async move|this,cx|{
            let value=task.await;
            let _=this.update(cx,|this,cx|{
                if this.catalog_ticket!=ticket{return;}
                this.loading=false;
                match value{
                    Ok(catalog)=>{
                        if this.settings.boolean("MainSortOnce",false)&&!this.settings.order.contains_key("pinned")&&!catalog.pinned.is_empty(){
                            this.settings.order.insert("pinned".into(),catalog.pinned.iter().map(|n|n.item.name_hash()).collect());this.persist();
                        }
                        diagnostics::event(this.settings.log_categories,diagnostics::ITEMS,"catalog_entries",catalog.search.len() as u64);
                        this.catalog=catalog;
                        if this.settings.boolean("PreCacheIcons",true){this.load_icons(cx);}
                        // Expanded rows must not retain entries from a removed program.
                        this.tree_children.clear();
                    }
                    Err(e)=>this.error=Some(e)
                }
                if std::mem::take(&mut this.refresh_pending){this.refresh(cx);}
                cx.notify();
            });
        }).detach();cx.notify();
    }
    fn load_icons(&mut self,cx:&mut Context<Self>){
        let mut requests=self.rows.borrow().iter().filter_map(|row|icons::IconQueue::for_row(&self.settings,&row.action)).collect::<Vec<_>>();
        if self.settings.boolean("PreCacheIcons",true){
            requests.extend(self.catalog.search.iter().filter_map(|n|icons::IconQueue::request(&self.settings,n)));
        }
        let Some((generation,batch))=self.icon_queue.start(requests)else{return;};
        let task=cx.background_spawn(async move{icons::resolve(batch)});
        cx.spawn(async move|this,cx|{
            let result=task.await;let _=this.update(cx,|this,cx|{if this.icon_queue.complete(generation,result){if this.settings.boolean("PreCacheIcons",true){this.load_icons(cx);}cx.notify();}});
        }).detach();
    }
    fn preview_autocomplete(&mut self,entry:&Entry,window:&mut Window,cx:&mut Context<Self>){
        // Update the edit box without issuing a new search: upstream
        // UpdateAutoComplete preserves the current result set on arrow keys.
        let path=entry.target.clone();
        self.autocomplete_preview=Some(path.clone());
        self.search.update(cx,|state,cx|state.set_value(path.as_str(),window,cx));
    }
    fn start_search(&mut self,cx:&mut Context<Self>){
        let query=self.search.read(cx).value().to_string();
        let ticket=self.search_ticket.fetch_add(1,Ordering::AcqRel)+1;
        self.indexed.clear();self.path_results.clear();self.search_warning=None;self.searching=false;
        let autocomplete=self.settings.boolean("SearchAutoComplete",true).then(||search_match::autocomplete_path(&query)).flatten();
        let path_mode=autocomplete.is_some();
        if !path_mode{self.autocomplete_cache.clear();}
        let autocomplete_cache=self.autocomplete_cache.clone();
        let files=self.settings.boolean("SearchFiles",true);
        let path=self.settings.boolean("SearchPrograms",true)&&self.settings.boolean("SearchPath",true);
        let subword=self.settings.boolean("SearchSubWord",true);
        if query.trim().is_empty()||(!files&&!path&&autocomplete.is_none()){cx.notify();return;}
        self.searching=true;
        let cancel=self.search_ticket.clone();
        let contents=self.settings.boolean("SearchContents",false);
        let scopes=if self.settings.boolean("SearchCategories",true){self.catalog.search_scopes.clone()}else{Vec::new()};
        let task=cx.background_spawn(async move{
            std::thread::sleep(std::time::Duration::from_millis(180));
            if cancel.load(Ordering::Acquire)!=ticket {return (Vec::new(),Ok(Vec::new()));}
            if let Some((directory,filter))=autocomplete{
                return (Vec::new(),autocomplete_cache.search(&directory,&filter,&cancel,ticket));
            }
            let paths=if path{shell_port::path_search(query.trim(),subword,&cancel,ticket)}else{Vec::new()};
            let indexed=if files{shell_port::indexed_search(query,contents,scopes,cancel,ticket)}else{Ok(Vec::new())};
            (paths,indexed)
        });
        cx.spawn(async move|this,cx|{
            let (paths,result)=task.await;
            let _=this.update(cx,|this,cx|{
                if this.search_ticket.load(Ordering::Acquire)!=ticket{return;}
                this.searching=false;this.path_results=paths;
                match result{Ok(items)=>{diagnostics::event(this.settings.log_categories,diagnostics::SEARCH,"index_results",items.len() as u64);this.indexed=items;},Err(e)=>this.search_warning=Some(if path_mode{format!("无法读取路径：{e}")}else{format!("Windows Search 暂不可用：{e}")})}
                cx.notify();
            });
        }).detach();cx.notify();
    }
    fn all_results(&self,cx:&App)->Vec<Entry>{
        let query=self.search.read(cx).value().to_string();
        if self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&query).is_some(){return self.indexed.clone();}
        let mut output=Vec::new();
        if self.settings.boolean("SearchPrograms",true){
            let mut nodes:Vec<_>=self.catalog.search.iter().filter(|n|{
                (!n.item.primary.is_modern||self.settings.boolean("SearchMetroApps",true))
                && search_match::matches(query.trim(),n.name(),self.settings.boolean("SearchSubWord",true))
            }).collect();
            let lower=query.to_lowercase();
            nodes.sort_by_key(|n|{
                let name=n.name().to_lowercase();
                let rank=if self.settings.boolean("SearchTrack",true){self.catalog.frequent.iter().position(|f|f.target().eq_ignore_ascii_case(n.target())).unwrap_or(usize::MAX)}else{usize::MAX};
                (if name==lower{0}else if name.starts_with(&lower){1}else{2},rank,name)
            });
            output.extend(nodes.into_iter().take(100).map(shell_port::search_entry));
            let mut seen=output.iter().map(|e|e.target.to_lowercase()).collect::<HashSet<_>>();
            output.extend(self.path_results.iter().filter(|e|seen.insert(e.target.to_lowercase())).cloned());
        }
        // Control Panel search uses the actual Shell catalog. The separately
        // configurable modern Settings subset is not a substitute for it.
        for node in self.catalog.settings.iter().filter(|_|self.settings.boolean("SearchPrograms",true)&&shell_port::control_panel_allowed()) {
            if search_match::matches(query.trim(),node.name(),true) {
                output.push(Entry{name:node.name().into(),target:node.target().into(),kind:Kind::Setting,icon:node.icon.clone()});
            }
        }
        if self.settings.boolean("SearchPrograms",true)&&self.settings.boolean("SearchMetroSettings",true)&&shell_port::control_panel_allowed() {
            for entry in &self.catalog.modern_settings {
                let keyword_search=self.settings.boolean("SearchKeywords",true);
                if search_match::matches(query.trim(),&entry.description,true)||keyword_search&&search_match::matches(query.trim(),&entry.keywords,true){
                    output.push(Entry::new(&entry.description,format!("ruststart-setting:{}",entry.filename),Kind::Setting));
                }
            }
            // Fallback routes remain available if this Windows build omits the manifest.
            if self.catalog.modern_settings.is_empty(){for row in ruststart::openshell::catalog::standard_commands() {
                let label=commands::command_label(&row.command);
                if search_match::matches(query.trim(),label,true) {
                    let item=MenuItem{name:row.command.clone(),kind:ItemKind::Command,command:Some(row.command.clone()),standard:Some(row),link:None,label:None,tip:None,icon:None,flags:Vec::new(),children:Vec::new()};
                    if let MenuAction::Shell(target)=commands::resolve(&item){
                        if target.starts_with("ms-settings:"){output.push(Entry::new(label,target,Kind::Setting));}
                    }
                }
            }}
        }
        output.extend(self.indexed.iter().cloned());
        let mut seen=HashSet::new();output.retain(|entry|seen.insert(entry.target.to_lowercase()));
        output
    }
    fn result_sections(&self,cx:&App)->Vec<search_groups::Section>{
        let entries=self.all_results(cx);
        if self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&self.search.read(cx).value().to_string()).is_some(){
            if entries.is_empty(){return Vec::new();}
            let total=entries.len();
            return vec![search_groups::Section{category:Category::Files,entries,total}];
        }
        let (collapsed,expanded)=if self.settings.style()==MenuStyle::Win7{
            let categories=search_groups::category_count(&entries,&self.catalog.search_scopes).max(1);
            ((self.search_view_rows/categories).max(3),self.search_view_rows.max(3))
        }else{
            (self.settings.integer("SearchResults",5).clamp(0,100)as usize,self.settings.integer("SearchResultsMax",20).clamp(0,200)as usize)
        };
        search_groups::sections_with_scopes(entries,collapsed,expanded,self.search_expanded,&self.catalog.search_scopes)
    }
    fn results(&self,cx:&App)->Vec<Entry>{
        self.result_sections(cx).into_iter().flat_map(|section|section.entries).collect()
    }
    fn scroll_hover(&mut self,down:bool,over:bool,cx:&mut Context<Self>){
        self.scroll_epoch=self.scroll_epoch.wrapping_add(1);let epoch=self.scroll_epoch;
        if !over{return;}
        let speed=self.settings.integer("MainMenuScrollSpeed",3);
        let executor=cx.background_executor().clone();
        cx.spawn(async move|this,cx|{
            loop{
                let keep=this.update(cx,|this,cx|{
                    if this.scroll_epoch!=epoch{return false;}
                    let moved=scroll_step(&this.scroll,down,speed);if moved{cx.notify();}moved
                }).unwrap_or(false);
                if !keep{return;}
                executor.timer(Duration::from_millis(40)).await;
            }
        }).detach();
    }
    fn navigate(&mut self,page:Page,cx:&mut Context<Self>){
        self.menu_item_edit=None;self.menu_raw_visible=false;
        if matches!(page,Page::Settings)&&self.settings_snapshot.is_none(){self.settings_snapshot=Some(self.settings.clone());}
        self.scroll_epoch=self.scroll_epoch.wrapping_add(1);
        self.close_popups_from(0,cx);
        if self.settings.style()==MenuStyle::Win7&&self.settings.boolean("MainMenuAnimate",true)&&matches!(page,Page::Home|Page::Programs|Page::Apps|Page::Jumps(..)){self.animation=hooks::menu_animation(&self.settings,false).map(|a|(Instant::now(),a));}
        if matches!(page,Page::Programs|Page::Apps|Page::Recent|Page::Folder(_,_,_,_)|Page::Commands(_,_)|Page::Jumps(_,_)){crate::menu_sound::play(&self.settings,"SoundPopup");}
        self.folder_ticket=self.folder_ticket.wrapping_add(1);
        self.navigation.push(self.page.clone());self.page=page;self.scroll.set_offset(point(px(0.),px(0.)));self.context=None;self.root_context=false;self.jump_context=None;self.pending_drop=None;self.confirmation=None;self.selected=0;cx.notify();
    }
    fn back(&mut self,cx:&mut Context<Self>){
        if self.menu_item_edit.take().is_some(){cx.notify();return;}
        self.scroll_epoch=self.scroll_epoch.wrapping_add(1);
        self.close_popups_from(0,cx);
        self.folder_ticket=self.folder_ticket.wrapping_add(1);self.page=self.navigation.pop().unwrap_or(Page::Home);
        if self.settings.style()==MenuStyle::Win7&&self.settings.boolean("MainMenuAnimate",true)&&matches!(self.page,Page::Home|Page::Programs|Page::Apps|Page::Jumps(..)){self.animation=hooks::menu_animation(&self.settings,false).map(|a|(Instant::now(),a));}
        self.scroll.set_offset(point(px(0.),px(0.)));self.context=None;self.root_context=false;self.jump_context=None;self.pending_drop=None;self.confirmation=None;cx.notify();
    }
    fn run_custom(&mut self,command:&str,cx:&mut Context<Self>){
        if command.trim().is_empty(){return;}
        self.close_popups_from(0,cx);
        match shell_port::execute_command(command){
            Ok(())=>{self.error=None;if let Some(h)=&self.hook{h.dismiss();}},
            Err(e)=>self.error=Some(e),
        }
        cx.notify();
    }
    fn internet_search(&mut self,query:&str,cx:&mut Context<Self>){
        self.close_popups_from(0,cx);
        match shell_port::internet_search(query){
            Ok(())=>{self.error=None;if let Some(h)=&self.hook{h.dismiss();}},
            Err(e)=>self.error=Some(e),
        }
        cx.notify();
    }
    fn launch(&mut self,target:&str,args:Option<&str>,admin:bool,cx:&mut Context<Self>){
        self.launch_with_tracking(target,args,admin,true,cx);
    }
    fn launch_with_tracking(&mut self,target:&str,args:Option<&str>,admin:bool,track:bool,cx:&mut Context<Self>){
        self.close_popups_from(0,cx);
        crate::menu_sound::play(&self.settings,"SoundCommand");
        let result=if let Some(id)=target.strip_prefix("ruststart-setting:"){
            self.catalog.modern_settings.iter().find(|s|s.filename==id).ok_or("找不到系统设置入口".to_owned()).and_then(crate::modern_port::open)
        }else{platform::launch_args(target,args,admin)};
        diagnostics::event(self.settings.log_categories,diagnostics::EXECUTE,"execute_success",u64::from(result.is_ok()));
        match result{
            Ok(())=>{
                if track&&self.settings.integer("RecentPrograms",1)==1&&!target.starts_with("ruststart-setting:"){
                    let appid=self.catalog.search.iter().find(|n|n.target().eq_ignore_ascii_case(target)&&n.item.primary.is_modern).and_then(|n|n.appid.clone());
                    if let Some(id)=appid{self.settings.recent.record_appid(&id);}else{self.settings.recent.record(target);}
                    self.persist();
                }
                self.catalog.new_targets.remove(&target.to_lowercase());
                shell_port::mark_new(&mut self.catalog.programs,&self.catalog.new_targets);
                shell_port::mark_new(&mut self.catalog.apps,&self.catalog.new_targets);
                shell_port::mark_new(&mut self.catalog.search,&self.catalog.new_targets);
                if let Page::Folder(_,rows,_,_)=&mut self.page{shell_port::mark_new(rows,&self.catalog.new_targets);}
                self.error=None;self.context=None;
                if let Some(h)=&self.hook{h.dismiss();}
            }
            Err(e)=>self.error=Some(e),
        }
        cx.notify();
    }
    fn load_folder(&mut self,title:String,roots:Vec<String>,items:Vec<MenuItem>,items_first:bool,cx:&mut Context<Self>){
        self.navigate(Page::Folder(title.clone(),Vec::new(),items.clone(),items_first),cx);
        let ticket=self.folder_ticket;let settings=self.settings.clone();
        let task=cx.background_spawn(async move{shell_port::children(roots,settings)});
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                if this.folder_ticket!=ticket{return;}
                match result{Ok(mut rows)=>{shell_port::mark_new(&mut rows,&this.catalog.new_targets);this.page=Page::Folder(title,rows,items,items_first);},Err(e)=>this.error=Some(e)}
                cx.notify();
            });
        }).detach();
    }
    fn inline_programs(&self)->bool{
        matches!(self.page,Page::Programs)&&self.settings.style()==MenuStyle::Win7&&self.settings.integer("ProgramsStyle",1)==1
    }
    fn tree_expanded(&self,node:&Node)->bool{self.tree_children.contains_key(node.target())}
    fn toggle_tree(&mut self,node:&Node,cx:&mut Context<Self>){
        if !node.folder(){self.node_click(node,cx);return;}
        let key=node.target().to_owned();
        if self.tree_children.remove(&key).is_some(){cx.notify();return;}
        crate::menu_sound::play(&self.settings,"SoundPopup");
        self.tree_ticket=self.tree_ticket.wrapping_add(1);
        let ticket=self.tree_ticket;
        self.tree_children.insert(key.clone(),(ticket,None));
        let roots=node.roots();let settings=self.settings.clone();
        let task=cx.background_spawn(async move{shell_port::children(roots,settings)});
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                if !this.tree_children.get(&key).is_some_and(|(t,_)|*t==ticket){return;}
                match result{
                    Ok(mut rows)=>{shell_port::mark_new(&mut rows,&this.catalog.new_targets);this.tree_children.insert(key,(ticket,Some(rows)));},
                    Err(e)=>{this.tree_children.remove(&key);this.error=Some(e);}
                }
                cx.notify();
            });
        }).detach();cx.notify();
    }
    fn tree_rows(&self)->Vec<(Node,usize,bool)>{
        let mut top=self.catalog.programs.clone();
        if self.settings.boolean("AllProgramsMetro",true){
            let item=ruststart::openshell::programs_tree::apps_folder("应用".into(),self.catalog.apps.iter().any(|n|n.item.is_new));
            top.push(Node{item,icon:None,appid:None,folder_target:None});
        }
        ruststart::openshell::programs_tree::flatten_visible(&top,|n|n.target().to_lowercase(),|n|{
            self.tree_children.get(n.target()).and_then(|(_,rows)|rows.as_deref())
        }).into_iter().map(|(node,depth)|(node.clone(),depth,self.tree_children.get(node.target()).is_some_and(|(_,rows)|rows.is_none()))).collect()
    }
    fn program_tree(&self,cx:&mut Context<Self>)->AnyElement{
        let mut tree=div().flex().flex_col().gap_1();
        for (i,(node,depth,loading)) in self.tree_rows().into_iter().enumerate(){
            tree=tree.child(div().when(self.settings.rtl(),|d|d.pr(px((depth.min(10)*14)as f32))).when(!self.settings.rtl(),|d|d.pl(px((depth.min(10)*14)as f32))).child(self.node_row(&node,false,format!("tree-{depth}-{i}"),false,cx)));
            if loading{tree=tree.child(div().pl(px(((depth+1).min(10)*14)as f32+8.)).text_xs().child("正在加载…"));}
        }
        tree.into_any_element()
    }
    fn node_click(&mut self,node:&Node,cx:&mut Context<Self>){
        if node.folder(){self.load_folder(node.name().into(),node.roots(),Vec::new(),false,cx)}else{self.launch(node.target(),None,false,cx)}
    }
    fn open_folder_target(&mut self,node:&Node,cx:&mut Context<Self>){
        if !self.settings.boolean("EnableExplorer",true){return;}
        let target=if self.settings.boolean("OpenTruePath",true){node.folder_target.as_deref().unwrap_or(node.target())}else{node.target()};
        self.launch(target,None,false,cx);
    }
    fn request_power(&mut self,power:PowerCommand,window:&mut Window,cx:&mut Context<Self>){
        self.close_popups_from(0,cx);
        if !shell_port::power_available(power,&self.settings){self.error=Some("当前 Windows 策略或会话不允许此电源操作".into());cx.notify();return;}
        if power==PowerCommand::ShutdownDialog||(power==PowerCommand::LogOff&&!self.settings.boolean("ConfirmLogOff",false)){
            if let Some(h)=&self.hook{h.dismiss();}
            let hwnd=HasWindowHandle::window_handle(&*window).ok().and_then(|handle|match handle.as_raw(){RawWindowHandle::Win32(h)=>Some(HWND(h.hwnd.get() as *mut _)),_=>None});
            if let Err(e)=shell_port::execute_power(power,hwnd,&self.settings){self.error=Some(e);}
        }else{self.confirmation=Some(power);}
        cx.notify();
    }
    fn primary_power(&self)->Option<PowerCommand>{
        let power=if self.settings.style()==MenuStyle::Win7{commands::shutdown_button(self.settings.integer("ShutdownCommand",1))}else{Some(PowerCommand::ShutdownDialog)};
        power.filter(|power|shell_port::power_available(*power,&self.settings))
    }
    fn command(&mut self,item:MenuItem,window:&mut Window,track:bool,cx:&mut Context<Self>){
        if item.command.as_deref().is_some_and(|cmd|!shell_port::command_available(cmd,&self.settings)){
            self.error=Some("当前 Windows 策略或会话不允许此操作".into());cx.notify();return;
        }
        let action=commands::resolve(&item);let label=self.settings.item_label(&item);
        match action{
            MenuAction::Programs=>self.navigate(Page::Programs,cx),
            MenuAction::Apps=>self.navigate(Page::Apps,cx),
            MenuAction::RecentPrograms=>self.navigate(Page::Recent,cx),
            MenuAction::Settings=>self.navigate(Page::Settings,cx),
            MenuAction::Search=>{
                if item.is_command("search_files")&&self.settings.style()!=MenuStyle::Win7{
                    let cmd=self.settings.text("SearchFilesCommand").filter(|s|!s.trim().is_empty()).unwrap_or_else(||"search-ms:".into());
                    self.run_custom(&cmd,cx);
                }else{self.search.update(cx,|state,cx|state.focus(window,cx));}
            },
            MenuAction::Submenu=>self.navigate(Page::Commands(label,item.children),cx),
            MenuAction::Power(PowerCommand::ShutdownDialog)=>self.request_power(PowerCommand::ShutdownDialog,window,cx),
            MenuAction::Folder(names)=>{
                let title=label.clone();let open=item.has_flag("NOEXPAND");
                match shell_port::known_targets(&names){
                    Ok(roots) if open=>{if let Some(target)=roots.first(){self.launch_with_tracking(target,None,false,track,cx);}},
                    Ok(roots)=>self.load_folder(title,roots,item.children.clone(),item.has_flag("ITEMS_FIRST"),cx),
                    Err(e)=>self.error=Some(e),
                }
            }
            MenuAction::Shell(target)=>{
                if item.is_command("control_panel")&&!item.has_flag("NOEXPAND")&&target.starts_with("::{"){
                    self.load_folder(label,vec![target],item.children.clone(),item.has_flag("ITEMS_FIRST"),cx);
                }else{self.launch_with_tracking(&target,None,false,track,cx);}
            },
            MenuAction::Command(command)=>{
                if let Err(e)=shell_port::execute_command(&command){self.error=Some(e);}else if let Some(h)=&self.hook{h.dismiss();}
            }
            MenuAction::RunDialog=>{
                if let Err(e)=shell_port::run_dialog(){self.error=Some(e);}else if let Some(h)=&self.hook{h.dismiss();}
            }
            MenuAction::Power(power)=>self.request_power(power,window,cx),
            MenuAction::WindowsSecurity=>{if let Some(h)=&self.hook{h.dismiss();}if let Err(e)=shell_port::windows_security(){self.error=Some(e);}},
            MenuAction::Unavailable(reason)=>self.error=Some(reason.into()),
            MenuAction::Help=>self.launch("https://github.com/YuukiRitoTeng/RustStart/blob/rewrite/open-shell/docs/open-shell-port.md",None,false,cx),
        }
        cx.notify();
    }
    fn pin_change(&mut self,node:Node,pinned:bool,cx:&mut Context<Self>){
        self.context=None;let settings=self.settings.clone();
        let task=cx.background_spawn(async move{
            if pinned{shell_port::unpin(&node,&settings)}else{shell_port::pin(&node,&settings)}
        });
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{match result{Ok(())=>this.refresh(cx),Err(e)=>this.error=Some(e)}cx.notify();});
        }).detach();
    }
    fn pin_paths(&mut self,paths:Vec<std::path::PathBuf>,cx:&mut Context<Self>){
        if paths.is_empty(){return;}
        let settings=self.settings.clone();
        let task=cx.background_spawn(async move{
            paths.iter().filter_map(|path|shell_port::pin_path(path,&settings).err().map(|e|format!("{}：{e}",path.display()))).collect::<Vec<_>>()
        });
        cx.spawn(async move|this,cx|{
            let errors=task.await;
            let _=this.update(cx,|this,cx|{if errors.is_empty(){crate::menu_sound::play(&this.settings,"SoundDrop");}this.error=(!errors.is_empty()).then(||errors.join("；"));this.refresh(cx);});
        }).detach();
    }
    fn prepare_file_edit(&mut self,node:Node,rename:bool,window:&mut Window,cx:&mut Context<Self>){
        if !shell_port::editable(node.target()){return;}
        if rename{
            let name=std::path::Path::new(node.target()).file_name().map(|n|n.to_string_lossy().into_owned()).unwrap_or_default();
            let field=cx.new(|cx|InputState::new(window,cx));
            field.update(cx,|state,cx|{state.set_value(name.as_str(),window,cx);state.focus(window,cx);});
            self.navigate(Page::Rename(node,field),cx);
        }else{self.navigate(Page::Recycle(node),cx);}
    }
    fn native_drag_out(&mut self,target:String,cx:&mut Context<Self>){
        if self.native_dragging||!hooks::left_button_down(){return;}
        self.context=None;self.native_dragging=true;self.native_drag_generation=self.native_drag_generation.wrapping_add(1);let ticket=self.native_drag_generation;
        let delay=Duration::from_millis(self.settings.integer("DragHideDelay",4000).clamp(0,30000) as u64);
        let executor=cx.background_executor().clone();
        cx.spawn(async move|this,cx|{
            let mut outside_since=Instant::now();
            loop{
                executor.timer(Duration::from_millis(100)).await;
                let outside=hooks::cursor_outside_owned_menu();if !outside{outside_since=Instant::now();}
                let expired=outside&&outside_since.elapsed()>=delay;
                let keep=this.update(cx,|this,cx|{
                    if !this.native_dragging||this.native_drag_generation!=ticket{return false;}
                    if expired{this.close_popups_from(0,cx);if let Some(h)=&this.hook{h.dismiss();}return false;}
                    true
                }).unwrap_or(false);
                if !keep{return;}
            }
        }).detach();
        let (tx,rx)=async_channel::bounded(1);
        match std::thread::Builder::new().name("ruststart-ole-drag".into()).spawn(move||{
            let _=tx.send_blocking(shell_port::native_drag_out(&target));
        }){
            Ok(_)=>{cx.spawn(async move|this,cx|{
                if let Ok(result)=rx.recv().await{
                    let _=this.update(cx,|this,cx|{this.native_dragging=false;if let Err(e)=result{this.error=Some(e);}cx.notify();});
                }
            }).detach();}
            Err(e)=>{self.native_dragging=false;self.error=Some(e.to_string());}
        }
        cx.notify();
    }
    fn prepare_create_item(&mut self,node:Node,shortcut:bool,window:&mut Window,cx:&mut Context<Self>){
        let Some(directory)=std::path::Path::new(node.target()).parent().filter(|p|p.is_absolute()&&p.is_dir()).map(std::path::Path::to_path_buf)else{return;};
        let name=cx.new(|cx|InputState::new(window,cx).placeholder("名称"));
        let target=shortcut.then(||cx.new(|cx|InputState::new(window,cx).placeholder("快捷方式目标（完整路径）")));
        self.navigate(Page::CreateItem(directory,name,target),cx);
    }
    fn create_menu_item(&mut self,directory:std::path::PathBuf,name:String,target:Option<String>,cx:&mut Context<Self>){
        let ticket=self.folder_ticket;
        let task=cx.background_spawn(async move{shell_port::create_menu_item(&directory,&name,target.as_deref())});
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                match result{Ok(())=>{if this.folder_ticket==ticket&&matches!(this.page,Page::CreateItem(..)){this.back(cx);}this.refresh(cx);},Err(e)=>this.error=Some(e)}
                cx.notify();
            });
        }).detach();
    }
    fn execute_file_edit(&mut self,node:Node,edit:shell_port::FileEdit,cx:&mut Context<Self>){
        self.back(cx);
        let (tx,rx)=async_channel::bounded(1);
        if let Some(h)=&self.hook{h.dismiss();}
        match std::thread::Builder::new().name("ruststart-file-edit".into()).spawn(move||{
            let _=tx.send_blocking(shell_port::edit_file(node.target(),edit));
        }){
            Ok(_)=>{cx.spawn(async move|this,cx|{
                if let Ok(result)=rx.recv().await{let _=this.update(cx,|this,cx|{
                    match result{Ok(())=>this.refresh(cx),Err(e)=>this.error=Some(e)}cx.notify();
                });}
            }).detach();}
            Err(e)=>self.error=Some(e.to_string()),
        }
        cx.notify();
    }
    fn finish_drop(&mut self,effect:shell_port::DropEffect,cx:&mut Context<Self>){
        let Some(drop)=self.pending_drop.take()else{return;};
        let (tx,rx)=async_channel::bounded(1);
        if let Some(h)=&self.hook{h.dismiss();}
        match std::thread::Builder::new().name("ruststart-file-drop".into()).spawn(move||{
            let _=tx.send_blocking(shell_port::drop_files(&drop.paths,&drop.destination,effect));
        }){
            Ok(_)=>{cx.spawn(async move|this,cx|{
                if let Ok(result)=rx.recv().await{let _=this.update(cx,|this,cx|{
                    match result{Ok(())=>{crate::menu_sound::play(&this.settings,"SoundDrop");this.refresh(cx)},Err(e)=>this.error=Some(e)}
                    cx.notify();
                });}
            }).detach();}
            Err(e)=>self.error=Some(e.to_string()),
        }
        cx.notify();
    }
    fn reorder(&mut self,source:&DragItem,target:u32,cx:&mut Context<Self>){
        if !source.pinned{self.pin_change(source.node.clone(),false,cx);return;}
        let mut order:Vec<_>=self.catalog.pinned.iter().map(|n|n.item.name_hash()).collect();
        let hash=source.node.item.name_hash();
        if hash==target{return;}
        if let Some(from)=order.iter().position(|v|*v==hash){
            let moved=order.remove(from);
            let to=order.iter().position(|v|*v==target).unwrap_or(order.len());order.insert(to,moved);
            self.settings.order.insert("pinned".into(),order);
            crate::menu_sound::play(&self.settings,"SoundDrop");
            self.persist();self.refresh(cx);
        }
    }
    fn native_context(&mut self,target:String,cx:&mut Context<Self>){
        self.context=None;
        if let Some(h)=&self.hook{h.dismiss();}
        let (tx,rx)=async_channel::bounded(1);
        match std::thread::Builder::new().name("ruststart-shell-context".into()).spawn(move||{
            let _=tx.send_blocking(shell_port::native_context(&target));
        }){
            Ok(_)=>{cx.spawn(async move|this,cx|{
                if let Ok(result)=rx.recv().await{
                    let _=this.update(cx,|this,cx|{
                        match result{Ok(true)=>this.refresh(cx), Ok(false)=>{},Err(e)=>this.error=Some(e)}
                        cx.notify();
                    });
                }
            }).detach();}
            Err(e)=>self.error=Some(e.to_string()),
        }
        cx.notify();
    }
    fn open_jump(&mut self,row:JumpEntry,cx:&mut Context<Self>){
        crate::menu_sound::play(&self.settings,"SoundCommand");
        let task=cx.background_spawn(async move{shell_port::open_jump(row)});
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                match result{Ok(())=>if let Some(h)=&this.hook{h.dismiss();},Err(e)=>this.error=Some(e)}
                cx.notify();
            });
        }).detach();
    }
    fn show_jumps(&mut self,n:Node,cx:&mut Context<Self>){
        let Some(id)=n.appid.clone()else{self.error=Some("无法取得应用模型 ID".into());cx.notify();return;};
        let title=format!("{} · 跳转列表",n.name());self.navigate(Page::Jumps(title.clone(),Vec::new()),cx);
        self.load_jumps(id,title,cx);
    }
    fn load_jumps(&mut self,id:String,title:String,cx:&mut Context<Self>){
        let ticket=self.folder_ticket;let maximum=self.settings.integer("MaxJumplists",10).clamp(1,40)as u32;
        let task=cx.background_spawn(async move{shell_port::jumps(id,maximum)});
        cx.spawn(async move|this,cx|{
            let result=task.await;let _=this.update(cx,|this,cx|{
                if this.folder_ticket!=ticket{return;}
                match result{Ok(groups)=>this.page=Page::Jumps(title,groups),Err(e)=>this.error=Some(e)}
                cx.notify();
            });
        }).detach();
    }
    fn filetime_now()->u64{
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().and_then(|t|u64::try_from(t.as_nanos()/100).ok()).unwrap_or(0)+ruststart::openshell::new_programs::UNIX_EPOCH
    }
    fn remove_recent(&mut self,node:&Node,cx:&mut Context<Self>){
        if self.settings.integer("RecentPrograms",1)==2{
            let key=node.appid.as_ref().map(|id|format!("APP:{}",id.to_lowercase())).unwrap_or_else(||node.target().to_lowercase());
            self.settings.frequent_hidden.insert(key,Self::filetime_now());
        }else{
            self.settings.recent.remove(node.target());
            if let Some(id)=&node.appid{self.settings.recent.remove(&format!("APP:{id}"));}
        }
        self.persist();self.context=None;self.refresh(cx);
    }
    fn clear_recent(&mut self,cx:&mut Context<Self>){
        if self.settings.integer("RecentPrograms",1)==2{self.settings.frequent_cleared_at=Self::filetime_now();self.settings.frequent_hidden.clear();}
        else{self.settings.recent.clear();}
        self.persist();self.refresh(cx);
    }
    fn recent(&self)->Vec<Node>{
        match self.settings.integer("RecentPrograms",1){
            1|2=>{},_=>return Vec::new(),
        }
        let max=self.settings.integer("MaxRecentPrograms",10).unsigned_abs().min(40)as usize;
        let mut recent=if self.settings.integer("RecentPrograms",1)==2{self.catalog.frequent.clone()}else{self.settings.recent.visible(max,|id|{
            self.catalog.search.iter().find(|n|(n.target().eq_ignore_ascii_case(id)||id.strip_prefix("APP:").is_some_and(|appid|n.appid.as_ref().is_some_and(|a|a.eq_ignore_ascii_case(appid))))&&(!n.item.primary.is_modern||self.settings.boolean("RecentMetroApps",true))&&!self.catalog.pinned.iter().any(|p|p.target().eq_ignore_ascii_case(id))).cloned()
        })};
        if self.settings.boolean("RecentSortName",false){recent.sort_by(|a,b|shell_port::compare_names(a.name(),b.name(),self.settings.boolean("NumericSort",true)));}
        else if self.settings.integer("MaxRecentPrograms",10)<0{recent.reverse();}
        recent
    }
    fn row_focus(&self,id:&str,column:usize,action:RowAction,cx:&mut Context<Self>)->(FocusHandle,ScrollAnchor){
        let pair=self.row_handles.borrow_mut().entry(id.into()).or_insert_with(||(cx.focus_handle().tab_stop(true),ScrollAnchor::for_handle(self.scroll.clone()))).clone();
        self.rows.borrow_mut().push(RowFocus{id:id.into(),column,focus:pair.0.clone(),anchor:pair.1.clone(),action});
        pair
    }
    fn handle_menu_key(&mut self,event:&KeyDownEvent,window:&mut Window,cx:&mut Context<Self>){
        let physical_key=event.keystroke.key.as_str();
        let key=if self.settings.rtl(){match physical_key{"left"=>"right","right"=>"left",_=>physical_key}}else{physical_key};
        let modifiers=event.keystroke.modifiers;
        let is_editor=matches!(self.page,Page::Settings|Page::Rename(_,_)|Page::CreateItem(_,_,_)|Page::Recycle(_)|Page::EditSetting(_,_,_)|Page::Backup(_)|Page::Customize(_, _));
        let query=self.search.read(cx).value().to_string();
        let search_enabled=self.settings.integer("SearchBox",1)!=0;
        let searching=search_enabled&&!query.trim().is_empty()&&!is_editor;
        if key=="escape" {
            self.root_hover_epoch=self.root_hover_epoch.wrapping_add(1);
            if std::mem::take(&mut self.root_context)||self.context.take().is_some()||self.jump_context.take().is_some()||self.pending_drop.take().is_some()||self.confirmation.take().is_some(){}
            else if !self.popups.is_empty(){self.close_popups_from(0,cx);self.menu_focus.focus(window,cx);}
            else if searching{self.search.update(cx,|state,cx|state.set_value("",window,cx));}
            else if matches!(self.page,Page::Settings){self.finish_settings(false,cx);}
            else if !matches!(self.page,Page::Home){self.back(cx);self.menu_focus.focus(window,cx);}
            else{self.close_popups_from(0,cx);if let Some(h)=&self.hook{h.dismiss();}else{cx.quit();}}
            cx.stop_propagation();cx.notify();return;
        }
        if key=="f"&&modifiers.control&&!modifiers.alt&&search_enabled&&!is_editor {
            self.search.update(cx,|state,cx|state.focus(window,cx));cx.stop_propagation();return;
        }
        if is_editor||self.confirmation.is_some()||self.context.is_some()||self.jump_context.is_some()||self.pending_drop.is_some(){return;}
        let rows=self.rows.borrow().clone();
        let current=rows.iter().position(|r|r.focus.is_focused(window));
        if key=="tab"&&searching&&!modifiers.shift&&!modifiers.control&&!modifiers.alt&&!modifiers.platform&&self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&query).is_some(){
            let entry=current.and_then(|i|match &rows[i].action{RowAction::Search(e)=>Some(e.clone()),_=>None}).or_else(||self.results(cx).get(self.selected).cloned());
            if let Some(entry)=entry{
                let path=entry.target;
                let already_previewed=self.autocomplete_preview.take().is_some();
                self.search.update(cx,|state,cx|{state.set_value(path.as_str(),window,cx);state.focus(window,cx);});
                if already_previewed{self.selected=0;self.start_search(cx);}
                cx.stop_propagation();return;
            }
        }
        if matches!(key,"f2"|"delete")&&!modifiers.control&&!modifiers.alt&&!modifiers.shift&&self.settings.boolean("EnableContextMenu",true){
            if let Some(RowAction::Node(node,_))=current.and_then(|i|rows.get(i)).map(|r|&r.action){
                self.prepare_file_edit(node.clone(),key=="f2",window,cx);cx.stop_propagation();return;
            }
        }
        if key=="menu"||(key=="f10"&&modifiers.shift){
            self.close_popups_from(0,cx);
            if let Some(row)=current.and_then(|i|rows.get(i)){
                match &row.action{
                    RowAction::Node(node,pinned) if self.settings.boolean("EnableContextMenu",true)&&!node.item.is_apps_folder=>self.context=Some((node.clone(),*pinned)),
                    RowAction::Jump(jump)=>self.jump_context=Some(jump.clone()),
                    RowAction::Search(entry)=>if let Some(node)=self.catalog.search.iter().find(|n|n.target().eq_ignore_ascii_case(&entry.target)){self.context=Some((node.clone(),false));},
                    _=>{},
                }
                cx.stop_propagation();cx.notify();return;
            }
        }
        if key=="enter"&&!modifiers.control&&!modifiers.alt&&!modifiers.platform{
            if let Some(row)=current.and_then(|i|rows.get(i)){
                match &row.action{
                    RowAction::Node(node,_) if row.id.starts_with("tree-")&&node.folder()=>self.toggle_tree(node,cx),
                    RowAction::Command(item) if item.is_command("shutdown_box")&&item.has_flag("SPLIT")=>if let Some(power)=self.primary_power(){self.request_power(power,window,cx);}else{self.activate_root_row(row.action.clone(),window,cx);},
                    action=>self.activate_root_row(action.clone(),window,cx),
                }
                cx.stop_propagation();cx.notify();return;
            }
        }
        if !searching&&!modifiers.control&&!modifiers.platform&&(current.is_some()||self.menu_focus.is_focused(window)||modifiers.alt)
            &&self.settings.boolean("EnableAccelerators",true)&&(!self.settings.boolean("AltAccelerators",false)||modifiers.alt){
            let mut chars=key.chars();
            if let Some(c)=chars.next().filter(|c|c.is_alphabetic()&&chars.next().is_none()){
                let labels=rows.iter().map(|r|{
                    if r.id.starts_with("recent-")&&self.settings.integer("RecentProgKeys",3)!=1{None}else{Some(r.action.label(&self.settings))}
                }).collect::<Vec<_>>();
                let labels=labels.iter().map(|label|label.as_deref()).collect::<Vec<_>>();
                if let Some(action)=navigation::select_mnemonic(&labels,current,c){
                    use navigation::MnemonicAction::*;
                    let i=match action{Select(i)|Activate(i)=>i};
                    let row=&rows[i];row.focus.focus(window,cx);row.anchor.scroll_to(window,cx);
                    if matches!(action,Activate(_)){
                        match &row.action{
                            RowAction::Node(n,_) if row.id.starts_with("tree-")&&n.folder()=>self.toggle_tree(n,cx),
                            RowAction::Node(n,_) if !n.folder()=>match menu_behavior::mnemonic(&self.settings,n.appid.is_some()){
                                menu_behavior::Mnemonic::Select=>{},
                                menu_behavior::Mnemonic::Run=>self.activate_root_row(row.action.clone(),window,cx),
                                menu_behavior::Mnemonic::OpenJumps=>self.show_jumps(n.clone(),cx),
                            },
                            _=>self.activate_root_row(row.action.clone(),window,cx),
                        }
                    }
                    cx.stop_propagation();cx.notify();return;
                }
            }
        }
        if modifiers.control||modifiers.alt||modifiers.platform{return;}
        if !searching&&self.settings.boolean("EnableAccelerators",true)&&!self.settings.boolean("AltAccelerators",false)&&matches!(self.page,Page::Home)&&matches!(self.settings.integer("RecentProgKeys",3),2|3)&&(current.is_some()||self.menu_focus.is_focused(window)){
            if let Some(digit)=key.parse::<usize>().ok().filter(|n|*n<10){
                let index=if digit==0{9}else{digit-1};
                if let Some(node)=self.recent().get(index).cloned(){self.launch(node.target(),None,false,cx);cx.stop_propagation();return;}
            }
        }
        if searching&&current.is_none()&&matches!(key,"up"|"down"|"pageup"|"pagedown"){
            let results=self.results(cx);let count=results.len();
            if count>0{
                self.selected=match key{"up"=>(self.selected.min(count-1)+count-1)%count,"pageup"=>self.selected.saturating_sub(self.search_view_rows),"pagedown"=>(self.selected+self.search_view_rows).min(count-1),_=>(self.selected+1)%count};
                if let Some(row)=rows.iter().find(|r|r.id.starts_with(&format!("result-{}-",self.selected))){row.anchor.scroll_to(window,cx);}
                if self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&query).is_some(){if let Some(entry)=results.get(self.selected){self.preview_autocomplete(entry,window,cx);}}
            }
            cx.stop_propagation();cx.notify();return;
        }
        let direction=match key {
            "up"=>Direction::Up,"down"=>Direction::Down,
            "home" if current.is_some()=>Direction::First,"end" if current.is_some()=>Direction::Last,
            "left" if current.is_some()=>Direction::Left,"right" if current.is_some()=>Direction::Right,
            _=>return,
        };
        if let Some(index)=current{
            let row=&rows[index];
            if row.id.starts_with("tree-")&&matches!(direction,Direction::Left|Direction::Right){
                if let RowAction::Node(node,_)=&row.action{
                    let depth=|r:&RowFocus|r.id.strip_prefix("tree-").and_then(|s|s.split('-').next()).and_then(|s|s.parse::<usize>().ok());
                    let level=depth(row).unwrap_or(0);
                    if direction==Direction::Right&&node.folder(){
                        if !self.tree_expanded(node){self.toggle_tree(node,cx);}
                        else if let Some(next)=rows.get(index+1).filter(|r|depth(r).is_some_and(|d|d>level)){next.focus.focus(window,cx);next.anchor.scroll_to(window,cx);}
                        cx.stop_propagation();cx.notify();return;
                    }
                    if direction==Direction::Left{
                        if self.tree_expanded(node){self.toggle_tree(node,cx);cx.stop_propagation();return;}
                        if let Some(parent)=rows[..index].iter().rev().find(|r|depth(r).is_some_and(|d|d<level)){
                            parent.focus.focus(window,cx);parent.anchor.scroll_to(window,cx);cx.stop_propagation();cx.notify();return;
                        }
                    }
                }
            }
        }
        if direction==Direction::Right{
            if let Some(row)=current.and_then(|i|rows.get(i)){
                match &row.action{
                    RowAction::Node(node,_) if node.folder()=>{self.activate_root_row(row.action.clone(),window,cx);cx.stop_propagation();return;}
                    RowAction::Command(item) if !item.children.is_empty()||matches!(commands::resolve(item),MenuAction::Folder(_))&&!item.has_flag("NOEXPAND")||matches!(commands::resolve(item),MenuAction::Programs|MenuAction::Apps)=>{self.activate_root_row(row.action.clone(),window,cx);cx.stop_propagation();return;}
                    _=>{},
                }
            }
        }
        let columns=rows.iter().map(|r|r.column).collect::<Vec<_>>();
        if let Some(i)=navigation::select(&columns,current,direction){
            let row=&rows[i];row.focus.focus(window,cx);row.anchor.scroll_to(window,cx);
            if searching&&self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&query).is_some(){if let RowAction::Search(entry)=&row.action{self.preview_autocomplete(entry,window,cx);}}
            cx.stop_propagation();cx.notify();
        }else if direction==Direction::Left&&!matches!(self.page,Page::Home){self.back(cx);self.menu_focus.focus(window,cx);cx.stop_propagation();}
    }
    fn icon_size(&self,key:&str,default:f32)->f32{
        let n=self.settings.integer(key,-1);if n>0{n.clamp(12,64) as f32}else{default}
    }
    fn node_row(&self,node:&Node,pinned:bool,id:String,grid:bool,cx:&mut Context<Self>)->AnyElement{
        let n=node.clone();let ctx_node=node.clone();let hover_node=node.clone();
        let folder=node.folder();
        let tree=id.starts_with("tree-");
        let large=!tree&&(id.starts_with("pin-")||id.starts_with("recent-"))&&self.theme.large_icons;
        let icon_size=if large{self.icon_size("LargeIconSize",32.)}else{self.icon_size("SmallIconSize",16.)};
        let row_height=(icon_size+self.theme.row_padding[1] as f32+self.theme.row_padding[3] as f32).max(self.theme.font_size.unwrap_or(12.)+6.).max(if self.theme.touch{44.}else{0.});
        let recent_number=id.strip_prefix("recent-").and_then(|i|i.parse::<usize>().ok()).filter(|i|*i<10&&self.settings.integer("RecentProgKeys",3)==2);
        let selection=self.theme.selection;let selection_text=self.theme.selection_text;
        let display_name=if let Some(i)=recent_number{format!("{}. {}",(i+1)%10,node.name())}else{node.name().to_owned()};
        let expanded=tree&&self.tree_expanded(node);
        let rtl=self.settings.rtl();
        let submenu_open=expanded||self.popups.iter().any(|p|p.key==format!("node:{}",node.target().to_lowercase()));
        let id=format!("{id}-{}",node.target());
        let (focus,anchor)=self.row_focus(&id,0,RowAction::Node(node.clone(),pinned),cx);
        let mut row=div().id(SharedString::from(id)).role(if tree{Role::TreeItem}else{Role::MenuItem}).aria_label(display_name.clone()).when(folder,|d|d.aria_expanded(submenu_open)).track_focus(&focus).anchor_scroll(Some(anchor)).focus(move|s|s.bg(rgb(selection)).text_color(rgb(selection_text))).cursor_pointer().hover(move|s|s.bg(rgb(selection)).text_color(rgb(selection_text)))
            .on_click(cx.listener(move|this,_,window,cx|if tree&&n.folder(){this.toggle_tree(&n,cx);}else{if n.folder()&&!n.item.is_apps_folder&&this.settings.boolean("SingleClickFolders",false){
                    this.open_folder_target(&n,cx);
                }else{this.activate_root_row(RowAction::Node(n.clone(),pinned),window,cx);}}));
        if !tree{row=row.on_hover(cx.listener(move|this,hover:&bool,window,cx|this.hover_root_row(RowAction::Node(hover_node.clone(),pinned),*hover,window,cx)));}
        if grid{
            row=row.w(px(102.)).h(px(self.icon_size("LargeIconSize",34.).max(34.)+54.)).p_2().flex().flex_col().items_center().justify_center().gap_2()
                .child(icon(node,self.icon_size("LargeIconSize",34.),&self.icon_queue)).child(div().max_w_full().text_sm().overflow_hidden().child(display_name.clone()));
        }else{
            row=row.w_full().h(px(row_height)).flex_none().px(px(self.theme.row_padding[0] as f32)).flex().items_center().gap_2().when(rtl,|d|d.flex_row_reverse().text_right()).child(icon(node,icon_size,&self.icon_queue))
                .child(div().flex_1().overflow_hidden().text_sm().child(display_name));
            if folder{
                let arrow=node.clone();
                row=row.child(div().id(SharedString::from(format!("folder-arrow-{}",node.target()))).px_2().role(Role::Button).aria_label(self.settings.ui_text("展开")).child(if expanded{"⌄"}else if rtl{"‹"}else{"›"})
                    .on_click(cx.listener(move|this,_,window,cx|{cx.stop_propagation();if tree{this.toggle_tree(&arrow,cx)}else{this.activate_root_row(RowAction::Node(arrow.clone(),pinned),window,cx);}})));
            }else if self.settings.boolean("EnableJumplists",true)&&node.appid.is_some(){
                let jump=node.clone();
                row=row.child(div().id(SharedString::from(format!("jump-arrow-{}",node.target()))).role(Role::Button).aria_label(self.settings.ui_text("跳转列表")).px_2().child("›")
                    .on_click(cx.listener(move|this,_,_,cx|{cx.stop_propagation();this.show_jumps(jump.clone(),cx);})));
            }
        }
        if node.item.is_new && self.settings.boolean("HighlightNew",true){row=row.bg(rgba(0x60824e66));}
        if self.settings.boolean("EnableContextMenu",true)&&!node.item.is_apps_folder{
            row=row.on_mouse_down(MouseButton::Right,cx.listener(move|this,_,_,cx|{cx.stop_propagation();this.root_context=false;this.close_popups_from(0,cx);this.context=Some((ctx_node.clone(),pinned));this.context_expanded=None;cx.notify();}));
        }
        if self.settings.boolean("EnableDragDrop",true)&&!node.item.is_apps_folder{
            let drag=DragItem{node:node.clone(),pinned};
            row=row.on_drag(drag,|value,_,_,cx|cx.new(|_|DragLabel(value.node.name().into())))
                .on_drag_move::<DragItem>(cx.listener(move|this,event:&DragMoveEvent<DragItem>,window,cx|{
                    if !this.native_dragging&&hooks::left_button_down()&&hooks::cursor_outside_owned_menu(){
                        if let Some(drag)=event.dragged_item().downcast_ref::<DragItem>(){
                            let target=drag.node.target().to_owned();
                            if cx.stop_active_drag(window){this.native_drag_out(target,cx);}
                        }
                    }
                }));
            if folder&&!tree{
                let internal_hover=node.clone();let external_hover=node.clone();
                row=row.on_drag_move::<DragItem>(cx.listener(move|this,event:&DragMoveEvent<DragItem>,window,cx|{
                    let action=RowAction::Node(internal_hover.clone(),pinned);
                    let over=event.bounds.contains(&event.event.position);
                    this.drag_hover_root(action,over,window,cx);
                })).on_drag_move::<ExternalPaths>(cx.listener(move|this,event:&DragMoveEvent<ExternalPaths>,window,cx|{
                    let action=RowAction::Node(external_hover.clone(),pinned);
                    this.drag_hover_root(action,event.bounds.contains(&event.event.position),window,cx);
                }));
            }
            if pinned {
                let hash=node.item.name_hash();
                row=row.on_drop(cx.listener(move|this,drag:&DragItem,_,cx|this.reorder(drag,hash,cx)));
            }else if folder&&std::path::Path::new(node.target()).is_dir(){
                let destination=std::path::PathBuf::from(node.target());let internal=destination.clone();
                row=row.on_drop(cx.listener(move|this,drag:&ExternalPaths,_,cx|{
                    this.pending_drop=Some(PendingDrop{paths:drag.paths().to_vec(),destination:destination.clone()});cx.notify();
                })).on_drop(cx.listener(move|this,drag:&DragItem,_,cx|{
                    let path=std::path::PathBuf::from(drag.node.target());
                    if path.is_absolute()&&path.exists(){this.pending_drop=Some(PendingDrop{paths:vec![path],destination:internal.clone()});cx.notify();}
                }));
            }
        }
        row.into_any_element()
    }
    fn command_row(&self,item:&MenuItem,id:String,column:usize,cx:&mut Context<Self>)->AnyElement{
        match item.kind{
            ItemKind::Separator=>return div().h(px(1.)).my_1().bg(rgba(0xc9d9e329)).into_any_element(),
            ItemKind::ColumnPadding=>return div().flex_1().min_h(px(0.)).into_any_element(),
            ItemKind::ColumnBreak|ItemKind::Ignore=>return div().into_any_element(),
            ItemKind::Command=>{}
        }
        if item.has_flag("INLINE")&&!item.children.is_empty(){
            let mut row=div().w_full().flex().flex_wrap().gap_1();
            for (i,child) in item.children.iter().enumerate(){
                let mut child=child.clone();child.flags.retain(|flag|!flag.eq_ignore_ascii_case("INLINE"));
                row=row.child(div().flex_1().min_w(px(0.)).child(self.command_row(&child,format!("{id}-inline-{i}"),column,cx)));
            }
            return row.into_any_element();
        }
        if item.is_command("search_box")||item.command.as_deref().is_some_and(|cmd|!shell_port::command_available(cmd,&self.settings)){return div().into_any_element();}
        let label=navigation::display_label(&self.settings.item_label(item));let item=item.clone();let hover_item=item.clone();let submenu=!item.has_flag("NOEXPAND")&&(!item.children.is_empty()||matches!(commands::resolve(&item),MenuAction::Folder(_)));
        let id=format!("{id}-{}",item.name);
        let (focus,anchor)=self.row_focus(&id,column,RowAction::Command(item.clone()),cx);
        let show_icons=column==0||(!self.theme.secondary_no_icons&&self.settings.style()!=MenuStyle::Win7);
        let (selection,selection_text)=if column==0{(self.theme.selection,self.theme.selection_text)}else{(self.theme.secondary_selection,self.theme.secondary_selection_text)};
        if item.is_command("shutdown_box")&&item.has_flag("SPLIT")&&submenu{
            if let Some(power)=self.primary_power(){
                let arrow=item.clone();let primary_id=format!("{id}-primary");let arrow_id=format!("{id}-arrow");
                return div().id(SharedString::from(id)).track_focus(&focus).anchor_scroll(Some(anchor)).flex().gap_1().items_center()
                    .child(div().flex_1().child(control(primary_id,power_action_label(&self.settings,power),false,cx.listener(move|this,_,window,cx|this.request_power(power,window,cx)))))
                    .child(control(arrow_id,"›",false,cx.listener(move|this,_,window,cx|this.activate_root_row(RowAction::Command(arrow.clone()),window,cx))))
                    .into_any_element();
            }
        }
        div().id(SharedString::from(id)).role(Role::MenuItem).aria_label(label.clone()).track_focus(&focus).anchor_scroll(Some(anchor)).focus(move|s|s.bg(rgb(selection)).text_color(rgb(selection_text))).w_full().min_h(px(if self.theme.touch{44.}else{0.})).px_2().when(column==0,|d|d.py_1()).when(column>0,|d|d.pt(px(self.theme.secondary_row_padding[1]as f32)).pb(px(self.theme.secondary_row_padding[3]as f32))).flex_none().flex().items_center().justify_between().gap_1().cursor_pointer().when(self.settings.rtl(),|d|d.flex_row_reverse().text_right()).when(submenu,|d|d.aria_expanded(self.popups.iter().any(|p|p.key==format!("command:{}",item.name))))
            .hover(move|s|s.bg(rgb(selection)).text_color(rgb(selection_text))).child(div().flex().items_center().gap_2().when_some(self.icon_queue.command(&item).filter(|_|show_icons),|d,path|d.child(img(path).size(px(self.icon_size("SmallIconSize",16.))))).child(div().text_sm().when(item.is_command("menu_settings")&&self.settings.boolean("BoldSettings",true),|d|d.font_weight(FontWeight::SEMIBOLD)).child(label))).when(submenu,|s|s.child(if self.settings.rtl(){"‹"}else{"›"}))
            .on_hover(cx.listener(move|this,hover:&bool,window,cx|this.hover_root_row(RowAction::Command(hover_item.clone()),*hover,window,cx)))
            .on_click(cx.listener(move|this,_,window,cx|this.activate_root_row(RowAction::Command(item.clone()),window,cx))).into_any_element()
    }
    fn set(&mut self,key:&str,value:SettingValue,cx:&mut Context<Self>){
        match self.settings.set(key,value){Ok(())=>{
            if key.starts_with("Skin")||matches!(key,"MenuStyle"|"SearchBox"|"OverrideDPI"|"EnableTouch"|"Language"|"ReportSkinErrors"){self.update_theme();}
            if key=="PinnedItemsPath"{self.restart_watch(cx);}
            if matches!(key,"CheckWinUpdates"|"RemoteShutdown"){self.check_windows_updates(cx);}
            if matches!(key,"DelayIcons"|"PreCacheIcons"|"InvertMetroIcons"){self.icon_queue.reset();}
            if let Some(h)=&self.hook{h.configure(&self.settings);}
            self.persist();self.refresh(cx);
        },Err(e)=>self.error=Some(e)}
        cx.notify();
    }
    fn update_menu_editor(&mut self,key:String,text:String,window:&mut Window,cx:&mut Context<Self>){
        let editor=cx.new(|cx|TextareaState::new(window,cx).rows(13).default_value(text));
        self.menu_item_edit=None;self.page=Page::Customize(key,editor);cx.notify();
    }
    fn menu_editor_ui(&self,key:&str,editor:&Entity<TextareaState>,cx:&mut Context<Self>)->AnyElement{
        use ruststart::openshell::{menu_editor::{self,Action},catalog};
        let style=self.settings.style();
        let text=editor.read(cx).value().to_string();
        if let Some(edit)=&self.menu_item_edit{return self.menu_item_fields_ui(key,editor,edit,cx);}
        let mut panel=div().flex().flex_col().gap_1().child(div().child(self.settings.ui_text("当前菜单项目")));
        if style==MenuStyle::Win7{
            panel=panel.child(div().flex().px_2().py_1().bg(rgb(0xe9e9e9)).child(div().flex_1().child("项目")).child(div().w(px(132.)).child("显示")).child(div().w(px(132.)).child("操作")));
        }
        for (n,row) in menu_editor::rows(style,&text).into_iter().enumerate(){
            let label=if row.label==row.command||row.label.starts_with('$'){self.settings.ui_text(commands::command_label(&row.command))}else{row.label.clone()};
            let edit_row=row.clone();let edit_source=editor.clone();
            let editable=!matches!(row.name.as_str(),"SEPARATOR"|"COLUMN_BREAK"|"COLUMN_PADDING");
            let mut line=div().flex().items_center().gap_1().pl(px((row.depth*12)as f32)).border_b_1().border_color(rgb(0xdddddd))
                .child(div().flex_1().overflow_hidden().text_sm().child(label))
                .when(style==MenuStyle::Win7,|d|d.child(div().w(px(70.)).child(if row.disabled{"不显示"}else{"显示"})))
                .when(editable,|d|d.child(settings_control(format!("edit-item-{n}"),"编辑…",false,cx.listener(move|this,_,window,cx|{
                    let values=menu_editor::fields_for_item(&edit_source.read(cx).value().to_string(),&edit_row);
                    let fields=values.into_iter().map(|value|{
                        let input=cx.new(|cx|InputState::new(window,cx));
                        input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));input
                    }).collect();
                    this.menu_item_edit=Some(MenuItemEdit{row:edit_row.clone(),fields});this.scroll.set_offset(point(px(0.),px(0.)));cx.notify();
                }))));
            let mut actions=Vec::new();
            if row.index>0{actions.push((Action::Up,"↑"));}
            if row.index+1<row.count{actions.push((Action::Down,"↓"));}
            if style==MenuStyle::Win7{actions.push((Action::Toggle,if row.disabled{"显示"}else{"隐藏"}));}
            actions.push((Action::Remove,"移除"));
            for (action,label) in actions{
                let row=row.clone();let editor=editor.clone();let key=key.to_owned();
                line=line.child(settings_control(format!("menu-edit-{n}-{action:?}"),self.settings.ui_text(label),false,cx.listener(move|this,_,window,cx|{
                    let text=editor.read(cx).value().to_string();
                    if let Some(text)=menu_editor::edit(style,&text,&row,action){this.update_menu_editor(key.clone(),text,window,cx);}
                    else{this.error=Some("菜单内容已变化，请刷新列表".into());cx.notify();}
                })));
            }
            panel=panel.child(line);
        }
        let mut choices=div().flex().flex_col().gap_1();
        let mut available=if style==MenuStyle::Win7{catalog::standard_commands7().iter().map(|c|c.command.as_str()).filter(|c|!matches!(*c,"programs"|"search_box"|"recent_programs"|"shutdown_box")).collect::<Vec<_>>()}else{catalog::standard_commands().iter().map(|c|c.command.as_str()).collect::<Vec<_>>()};
        if !available.contains(&"separator"){available.push("separator");}
        for command in available{
            let editor=editor.clone();let key=key.to_owned();
            let label=self.settings.ui_text(commands::command_label(command));
            choices=choices.child(settings_control(format!("menu-add-{command}"),label,false,cx.listener(move|this,_,window,cx|{
                let text=editor.read(cx).value().to_string();
                if let Some(text)=menu_editor::add(style,&text,"Items",command){this.update_menu_editor(key.clone(),text,window,cx);}
            })));
        }
        div().flex().gap_3()
            .child(div().flex_1().min_w(px(0.)).border_1().border_color(rgb(0xb0b0b0)).p_2().child(panel))
            .child(div().w(px(180.)).flex_none().flex().flex_col().gap_1().child(self.settings.ui_text("可用命令"))
                .child(div().border_1().border_color(rgb(0xb0b0b0)).p_1().child(choices))).into_any_element()
    }
    fn menu_item_fields_ui(&self,key:&str,editor:&Entity<TextareaState>,edit:&MenuItemEdit,cx:&mut Context<Self>)->AnyElement{
        use ruststart::openshell::{menu_editor,settings_text::tokens};
        let mut form=div().flex().flex_col().gap_2().child(div().font_weight(FontWeight::SEMIBOLD).child(format!("编辑菜单项目 ({})",edit.row.name)));
        for (label,field) in ["命令","链接","标签","提示","图标","设置标志"].into_iter().zip(&edit.fields){
            form=form.child(div().flex().items_center().gap_2().child(div().w(px(90.)).child(label)).child(div().flex_1().child(Input::new(field))));
        }
        let raw=&edit.fields[5];
        let flags=tokens(&raw.read(cx).value().to_string(),"|, ;\t");
        let mut checkboxes=div().flex().flex_wrap().gap_1();
        for (flag,label) in [("SORT_ZA","倒序"),("SORT_ZA_CHILDREN","子菜单倒序"),("SORT_ONCE","仅排序一次"),
            ("OPEN_UP","向上展开"),("OPEN_UP_CHILDREN","子菜单向上展开"),("INLINE","内联子项"),("SPLIT","分离按钮"),
            ("NOEXPAND","不展开"),("MULTICOLUMN","多列"),("TRACK_RECENT","记录最近使用"),("NOTRACK_RECENT","不记录历史"),
            ("NOEXTENSIONS","隐藏扩展名"),("SINGLE_EXPAND","单次展开")]{
            let active=flags.iter().any(|f|f.eq_ignore_ascii_case(flag));let input=raw.clone();
            checkboxes=checkboxes.child(settings_control(format!("item-flag-{flag}"),format!("{} {label}",if active{"☑"}else{"☐"}),active,cx.listener(move|_,_,window,cx|{
                let mut flags=tokens(&input.read(cx).value().to_string(),"|, ;\t");
                if flags.iter().any(|f|f.eq_ignore_ascii_case(flag)){flags.retain(|f|!f.eq_ignore_ascii_case(flag));}else{flags.push(flag.into());}
                input.update(cx,|state,cx|state.set_value(flags.join("|"),window,cx));cx.notify();
            })));
        }
        let row=edit.row.clone();let fields=edit.fields.clone();let editor=editor.clone();let key=key.to_owned();let style=self.settings.style();
        form.child(checkboxes).child(div().flex().justify_end().gap_2()
            .child(settings_control("edit-item-confirm","确定",true,cx.listener(move|this,_,window,cx|{
                let values=fields.iter().map(|f|f.read(cx).value().to_string()).collect::<Vec<_>>();
                let text=editor.read(cx).value().to_string();
                if let Some(text)=menu_editor::edit_fields(style,&text,&row,&values){this.error=None;this.update_menu_editor(key.clone(),text,window,cx);}else{this.error=Some("菜单项目已变化或字段为空/无效".into());cx.notify();}
            })))
            .child(settings_control("edit-item-cancel","取消",false,cx.listener(|this,_,_,cx|{this.menu_item_edit=None;cx.notify();})))).into_any_element()
    }
    fn user_portrait(&self,cx:&mut Context<Self>)->AnyElement{
        let picture=self.settings.text("UserPicturePath").map(std::path::PathBuf::from).filter(|p|p.is_file()).or_else(crate::skin_port::user_picture);
        let user=self.settings.text("MenuUsername").filter(|n|!n.trim().is_empty()&&self.settings.style()!=MenuStyle::Win7).unwrap_or_else(||std::env::var("USERNAME").unwrap_or_else(|_|"当前用户".into()));
        let size=self.theme.user_image_size.clamp(24,72) as f32;
        div().flex_none().flex().flex_col().items_center().py_1()
            .child(div().id("user-picture-command").size(px(size)).role(Role::Button).aria_label("账户头像").cursor_pointer().border_1().border_color(rgba((self.theme.text<<8)|0x55)).flex().items_center().justify_center().child(if let Some(path)=picture{img(path).size(px(size)).into_any_element()}else{div().child(user.chars().next().unwrap_or('?').to_string()).into_any_element()})
                .on_click(cx.listener(|this,_,_,cx|{let cmd=this.settings.text("UserPictureCommand").unwrap_or_default();this.run_custom(&cmd,cx);})))
            .child(div().id("user-name-command").cursor_pointer().child(user).on_click(cx.listener(|this,_,_,cx|{let cmd=this.settings.text("UserNameCommand").unwrap_or_default();this.run_custom(&cmd,cx);}))).into_any_element()
    }
    fn skin_options_panel(&self,cx:&mut Context<Self>)->AnyElement{
        let (name,_,key)=crate::skin_port::keys(self.settings.style());
        let skin_name=self.settings.text(name).unwrap_or_default();
        let mut panel=div().flex().flex_col().gap_1();
        if !matches!(skin_name.as_str(),"Immersive"|"Windows Aero"|""){return panel.into_any_element();}
        let current=self.settings.text(key).unwrap_or_default();
        let controls=crate::skin_port::builtin_options(self.settings.style(),&current);
        panel=panel.child(div().flex().gap_2()
            .child(settings_control("default-immersive","Immersive",true,cx.listener(move|this,_,_,cx|this.set(name,SettingValue::Text("Immersive".into()),cx))))
            .child(settings_control("reset-skin-options","恢复默认皮肤选项",false,cx.listener(move|this,_,_,cx|{this.settings.reset(key);this.update_theme();this.persist();cx.notify();}))));
        for option in controls{
            let label=match option.name.as_str(){
                "LIGHT"=>"浅色","DARK"=>"深色","AUTO"=>"跟随系统","NO_ICONS"=>"第二列不显示图标","CAPTION"=>"显示标题",
                "USER_IMAGE"=>"显示用户头像","USER_NAME"=>"显示用户名","CENTER_NAME"=>"用户名居中","SMALL_ICONS"=>"小图标",
                "OPAQUE"=>"不透明","DISABLE_MASK"=>"禁用遮罩","BLACK_TEXT"=>"黑色文字","BLACK_FRAMES"=>"黑色边框",
                "TRANSPARENT_LESS"=>"较低透明度","TRANSPARENT_MORE"=>"较高透明度",_=>option.name.as_str(),
            }.to_owned();
            let active=option.active;let name=option.name.clone();let peers=option.peers.clone();
            if !option.available{
                panel=panel.child(div().text_color(rgb(0x999999)).child(format!("☐ {label}")));continue;
            }
            let glyph=if option.peers.is_empty(){if active{"☑"}else{"☐"}}else{if active{"◉"}else{"○"}};
            panel=panel.child(div().id(SharedString::from(format!("skin-opt-{name}"))).cursor_pointer().px_2().py_1().hover(|d|d.bg(rgb(0xe6effa))).child(format!("{glyph} {label}"))
                .on_click(cx.listener(move|this,_,_,cx|{
                    let current=this.settings.text(key).unwrap_or_default();
                    let value=ruststart::openshell::skin::change_bool_option(&current,&name,&peers,!active);
                    this.set(key,SettingValue::Text(value),cx);
                })));
        }
        panel.into_any_element()
    }
    fn open_backup(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let path=runtime_settings::settings_path().map(|p|p.with_file_name("start-menu-backup.xml").to_string_lossy().into_owned()).unwrap_or_default();
        let field=cx.new(|cx|InputState::new(window,cx).placeholder("XML 文件完整路径"));
        field.update(cx,|state,cx|state.set_value(path.as_str(),window,cx));
        self.backup_notice=None;self.navigate(Page::Backup(field),cx);
    }
    fn finish_settings(&mut self,accept:bool,cx:&mut Context<Self>){
        if let Some(snapshot)=self.settings_snapshot.clone().filter(|_|!accept){
            // Keep history and explicit maintenance/file operations, but roll
            // back configuration edits and their current-user integrations.
            let old_auto=snapshot.boolean("AutoStart",true);
            let old_pin=!snapshot.boolean("DisablePinExt",false);
            if self.settings.boolean("AutoStart",true)!=old_auto&&!self.settings.locked("AutoStart"){
                if let Err(e)=crate::lifecycle::autostart(old_auto){self.error=Some(e);cx.notify();return;}
            }
            if !self.settings.boolean("DisablePinExt",false)!=old_pin&&!self.settings.locked("DisablePinExt"){
                if let Err(e)=crate::lifecycle::pin_menu(old_pin){self.error=Some(e);cx.notify();return;}
            }
            self.settings.overrides=snapshot.overrides;self.persist();self.update_theme();
            if let Some(h)=&self.hook{h.configure(&self.settings);}
            self.restart_watch(cx);self.refresh(cx);
        }
        self.settings_snapshot=None;self.page=Page::Home;self.navigation.clear();self.root_context=false;self.scroll.set_offset(point(px(0.),px(0.)));cx.notify();
    }
    fn settings_header(&self,cx:&mut Context<Self>)->AnyElement{
        let mut tabs=div().flex().flex_wrap().gap_1();
        let all=self.settings_all||!self.settings_query.read(cx).value().trim().is_empty();
        for &(id,label) in SETTINGS_TABS{
            if !all&&!matches!(id,"MenuStyleGroup"|"Basic"|"Skin"|"CustomMenu"){continue;}
            if id=="SpecialItems"&&self.settings.style()==MenuStyle::Win7{continue;}
            tabs=tabs.child(settings_control(format!("settings-tab-{id}"),self.settings.ui_text(label),self.settings_tab==id,cx.listener(move|this,_,window,cx|{
                this.settings_tab=id;this.settings_query.update(cx,|state,cx|state.set_value("",window,cx));this.scroll.set_offset(point(px(0.),px(0.)));cx.notify();
            })));
        }
        div().flex_none().flex().flex_col().gap_2().child(div().flex().items_center().gap_3()
            .child(div().w(px(230.)).child(Input::new(&self.settings_query)))
            .child(settings_control("show-all-settings",if self.settings_all{"☑ 显示所有设置"}else{"☐ 显示所有设置"},false,cx.listener(|this,_,_,cx|{this.settings_all=!this.settings_all;if !this.settings_all{this.settings_tab="Basic";}this.scroll.set_offset(point(px(0.),px(0.)));cx.notify();})))
            .child(div().flex_1())
            .child(settings_control("settings-help","帮助…",false,cx.listener(|this,_,_,cx|if let Err(e)=shell_port::execute_command("https://open-shell.github.io/Open-Shell-Menu/"){this.error=Some(e);cx.notify();}))))
            .child(tabs).into_any_element()
    }
    fn settings_ui(&self,cx:&mut Context<Self>)->AnyElement{
        let query=self.settings_query.read(cx).value().trim().to_lowercase();
        let group=|g:&str|query.is_empty()&&self.settings_tab==g||!query.is_empty()&&ruststart::openshell::catalog::settings().iter().any(|d|source_group(&d.group)==g&&(d.name.to_lowercase().contains(&query)||d.declaration.to_lowercase().contains(&query)));
        let visible=|key:&str,label:&str|{
            let decl=ruststart::openshell::catalog::settings().iter().find(|d|d.name==key&&d.kind!="GROUP"&&d.kind!="RADIO");
            if !query.is_empty(){return key.to_lowercase().contains(&query)||label.to_lowercase().contains(&query);}
            decl.map_or(self.settings_tab=="Basic",|d|source_group(&d.group)==self.settings_tab||self.settings_tab=="Basic"&&d.declaration.contains("FLAG_BASIC"))
        };
        let mut panel=div().flex().flex_col().gap_2().p_3();
        if group("MenuStyleGroup"){
        panel=panel.child(div().child(self.settings.ui_text("请选择开始菜单样式。")));
        let mut styles=div().flex().gap_2();
        for (value,name,style) in [(0,"经典单列",MenuStyle::Classic1),(1,"经典双列",MenuStyle::Classic2),(2,"Windows 7 双列",MenuStyle::Win7)]{
            let preview=crate::skin_port::style_preview(value as usize);
            styles=styles.child(div().flex_1().flex().flex_col().items_center().gap_2()
                .child(settings_control(format!("style-{value}"),format!("{} {name}",if self.settings.style()==style{"◉"}else{"○"}),self.settings.style()==style,cx.listener(move|this,_,_,cx|this.set("MenuStyle",SettingValue::Int(value),cx))))
                .when_some(preview,|d,(image,w,h)|d.child(div().id(SharedString::from(format!("style-preview-{value}"))).cursor_pointer().child(img(ImageSource::Render(image)).w(px(w)).h(px(h))).on_click(cx.listener(move|this,_,_,cx|this.set("MenuStyle",SettingValue::Int(value),cx)))))
                .child(settings_control(format!("style-skin-{value}"),"选择皮肤…",false,cx.listener(move|this,_,_,cx|{this.set("MenuStyle",SettingValue::Int(value),cx);this.settings_tab="Skin";this.scroll.set_offset(point(px(0.),px(0.)));cx.notify();}))));
        }
        panel=panel.child(styles).child(div().border_t_1().border_color(rgb(0xc8c8c8)).pt_2().child("保留 Windows 原生任务栏和开始按钮外观"));
        }
        if visible("ProgramsStyle","全部程序")&&self.settings.style()==MenuStyle::Win7{
            let mut modes=div().flex().gap_2();
            for (value,label) in [(0,"独立程序列表"),(1,"内嵌程序树"),(2,"隐藏全部程序入口")]{
                modes=modes.child(settings_control(format!("programs-style-{value}"),label,self.settings.integer("ProgramsStyle",1)==value,cx.listener(move|this,_,_,cx|this.set("ProgramsStyle",SettingValue::Int(value),cx))));
            }
            panel=panel.child(div().text_lg().child(self.settings.ui_text("全部程序"))).child(modes);
        }
        if group("Controls")||group("Basic"){

        for (trigger,label) in [(Trigger::Win,"Win 单键"),(Trigger::ShiftWin,"Shift + Win 单独按键"),(Trigger::Click,"开始按钮左键"),(Trigger::ShiftClick,"Shift + 开始按钮左键"),(Trigger::Middle,"开始按钮中键"),(Trigger::Hover,"开始按钮悬停")] {
            let key=trigger.setting();let mode=self.settings.integer(key,2);let command=trigger.command();
            let mut choices=div().flex().flex_wrap().gap_1();
            for (value,name) in [(0,"无操作"),(1,"RustStart"),(2,"Windows"),(3,"执行命令"),(5,"显示桌面")]{
                if value==5&&trigger!=Trigger::Win{continue;}
                choices=choices.child(settings_control(format!("{key}-{value}"),name,mode==value,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int(value),cx))));
            }
            panel=panel.child(div().flex().flex_col().gap_1().child(self.settings.ui_text(label)).child(choices));
            if mode==3{
                let value=self.settings.text(command).unwrap_or_default();
                panel=panel.child(div().flex().items_center().gap_2().child(div().flex_1().overflow_hidden().child(value))
                    .child(settings_control(format!("{command}-edit"),"编辑命令",false,cx.listener(move|this,_,window,cx|{
                        let value=this.settings.text(command).unwrap_or_default();let input=cx.new(|cx|InputState::new(window,cx));
                        input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                        this.navigate(Page::EditSetting(command.into(),format!("{label}命令"),input),cx);
                    }))));
            }
        }
        for (key,label) in [("CSMHotkey","RustStart 自定义快捷键"),("WSMHotkey","原生开始菜单自定义快捷键")]{
            let value=ruststart::trigger::Hotkey::format(self.settings.integer(key,0));
            panel=panel.child(div().flex().items_center().gap_2().child(div().flex_1().child(self.settings.ui_text(label)))
                .child(if value.is_empty(){"未绑定".into()}else{value})
                .child(settings_control(format!("{key}-edit"),"编辑",false,cx.listener(move|this,_,window,cx|{
                    let value=ruststart::trigger::Hotkey::format(this.settings.integer(key,0));
                    let input=cx.new(|cx|InputState::new(window,cx).placeholder("Ctrl+Alt+K（留空清除）"));
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                })))
                .child(settings_control(format!("{key}-clear"),"清除",false,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int(0),cx)))));
        }
        if self.settings.integer("Hover",0)!=0{
            let delay=self.settings.integer("StartHoverDelay",1000).clamp(100,10000);
            panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text("鼠标悬停延时")).child(div().flex().items_center().gap_1()
                .child(settings_control("start-hover-less","−",false,cx.listener(move|this,_,_,cx|this.set("StartHoverDelay",SettingValue::Int((delay-100).max(100)),cx))))
                .child(format!("{delay} ms"))
                .child(settings_control("start-hover-more","+",false,cx.listener(move|this,_,_,cx|this.set("StartHoverDelay",SettingValue::Int((delay+100).min(10000)),cx))))));
        }
        }
        if group("GeneralBehavior")||group("ContextMenu")||group("Basic"){
        panel=panel.child(div().child(self.settings.ui_text("系统集成（仅当前用户）")));
        for (key,label,enabled) in [("autorun","登录时启动",crate::lifecycle::autostart_enabled()),("pin-context","资源管理器右键固定",crate::lifecycle::pin_menu_enabled())]{
            match enabled{
                Ok(enabled)=>{panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label))
                    .child(settings_control(key,if enabled{"关闭"}else{"开启"},enabled,cx.listener(move|this,_,_,cx|{
                        let setting=if key=="autorun"{"AutoStart"}else{"DisablePinExt"};
                        if this.settings.locked(setting)||!this.save_allowed{this.error=Some("设置受策略限制或配置文件不可写".into());cx.notify();return;}
                        let result=if key=="autorun"{crate::lifecycle::autostart(!enabled)}else{crate::lifecycle::pin_menu(!enabled)};
                        match result{Ok(())=>{
                            let value=if key=="autorun"{!enabled}else{enabled};
                            this.set(setting,SettingValue::Bool(value),cx);
                        },Err(e)=>{this.error=Some(e);cx.notify();}}
                    }))));},
                Err(e)=>{panel=panel.child(div().text_sm().child(format!("{label}：{e}")));},
            }
        }
        }
        if group("Skin")||group("GeneralBehavior"){
        let (skin,variation,_options)=crate::skin_port::keys(self.settings.style());
        for (key,label) in [(skin,"皮肤文件"),(variation,"皮肤变体"),("MenuUsername","显示用户名"),("UserNameCommand","用户名点击命令"),("UserPictureCommand","头像点击命令")]{
            if !visible(key,label){continue;}
            let value=self.settings.text(key).unwrap_or_default();
            panel=panel.child(div().flex().gap_2().items_center().justify_between().child(div().flex_1().overflow_hidden().child(format!("{label}：{value}")))
                .child(settings_control(format!("edit-{key}"),"编辑",false,cx.listener(move|this,_,window,cx|{
                    let value=this.settings.text(key).unwrap_or_default();
                    let input=cx.new(|cx|InputState::new(window,cx));
                    input.update(cx,|i,cx|i.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                }))));
        }
        }
        if group("AllProgramsSkin"){
        for (key,label) in [("SkinA","独立程序菜单皮肤"),("SkinVariationA","独立程序菜单变体")]{
            let value=self.settings.text(key).unwrap_or_default();
            panel=panel.child(div().flex().items_center().gap_2().child(div().flex_1().child(format!("{label}：{value}")))
                .child(settings_control(format!("edit-{key}"),self.settings.ui_text("编辑"),false,cx.listener(move|this,_,window,cx|{
                    let value=this.settings.text(key).unwrap_or_default();
                    let input=cx.new(|cx|InputState::new(window,cx));
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                }))));
        }
        panel=panel.child(settings_control("programs-skin-options","独立程序菜单皮肤选项",false,cx.listener(|this,_,window,cx|{
            let value=this.settings.text("SkinOptionsA").unwrap_or_default();
            let editor=cx.new(|cx|TextareaState::new(window,cx).rows(10).default_value(value));
            this.navigate(Page::Customize("SkinOptionsA".into(),editor),cx);
        })));
        }
        if group("Skin"){
        let (_,_,options)=crate::skin_port::keys(self.settings.style());
        panel=panel.child(self.skin_options_panel(cx));
        panel=panel.child(settings_control("skin-options",self.settings.ui_text("编辑皮肤选项"),false,cx.listener(move|this,_,window,cx|{
            let value=this.settings.text(options).unwrap_or_default();
            let editor=cx.new(|cx|TextareaState::new(window,cx).rows(10).default_value(value));
            this.navigate(Page::Customize(options.into(),editor),cx);
        })));
        }
        if visible("GlassOpacity","菜单透明度"){
        panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text("菜单透明度")).child(div().flex().items_center().gap_2()
            .child(settings_control("glass-less","−",false,cx.listener(|this,_,_,cx|{let value=(this.settings.integer("GlassOpacity",50)-5).max(20);this.set("GlassOpacity",SettingValue::Int(value),cx);})))
            .child(format!("{}%",self.settings.integer("GlassOpacity",50).clamp(20,100)))
            .child(settings_control("glass-more","+",false,cx.listener(|this,_,_,cx|{let value=(this.settings.integer("GlassOpacity",50)+5).min(100);this.set("GlassOpacity",SettingValue::Int(value),cx);})))));
        }
        for (key,label) in [
            ("SingleClickFolders","单击打开文件夹（箭头展开）"),("OpenTruePath","打开快捷方式指向的文件夹"),
            ("SelectLastShutdown","打开电源菜单时选中末项"),("HybridShutdown","允许混合关机"),
            ("ShowNextToTaskbar","与任务栏保留间距"),("AlignToWorkArea","对齐屏幕工作区域"),
            ("ReportSkinErrors","报告皮肤解析错误"),("GlassOverride","使用自定义玻璃颜色"),
            ("SubMenuAnimationAlways","每次展开子菜单均播放动画"),("MainMenuAnimate","菜单页面切换动画"),("EnableExplorer","允许从菜单打开文件夹"),
            ("CheckWinUpdates","检测待重启的 Windows 更新"),("StartScreenShortcut","显示原生开始菜单入口"),
            ("CascadingMenu","右键菜单分组 RustStart 操作"),("SameSizeColumns","等宽菜单列"),("BoldSettings","强调菜单设置入口"),
            ("ConfirmLogOff","注销前确认"),("MenuShadow","菜单窗口阴影"),
            ("PreCacheIcons","预加载程序图标"),("DelayIcons","异步加载未缓存图标"),("InvertMetroIcons","单色应用图标使用系统强调色"),
        ]{
            if !visible(key,label)||!self.settings.enabled(key){continue;}
            let enabled=self.settings.boolean(key,false);
            panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label))
                .child(settings_control(format!("advanced-{key}"),if enabled{"开启"}else{"关闭"},enabled,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Bool(!enabled),cx)))));
        }
        for (key,label) in [
            ("MenuDelay","菜单展开延时（毫秒，-1 使用系统设置）"),("ProgramsMenuDelay","全部程序展开延时（%）"),("SplitMenuDelay","分离菜单延时（%）"),
            ("ProgramsWidth","全部程序宽度（字符）"),("JumplistWidth","跳转列表宽度（字符）"),("MinMainHeight","主菜单最小高度（行）"),
            ("MaxMainMenuWidth","经典主菜单宽度上限（字符）"),("MaxMenuWidth","子菜单宽度上限（字符）"),
            ("HorizontalMenuOffset","水平偏移"),("VerticalMenuOffset","垂直偏移"),
            ("GlassColor","玻璃颜色（COLORREF，十进制）"),("GlassIntensity","玻璃色度（%）"),("GlassBlending","玻璃混合（%）"),
            ("UserPicturePath","自定义头像图片路径"),("MenuCaption","经典菜单标题"),
            ("InfotipDelay","项目提示显示/隐藏延时（毫秒，逗号分隔）"),("FolderInfotipDelay","文件夹提示显示/隐藏延时（毫秒，逗号分隔）"),
            ("MainMenuAnimationSpeed","主菜单动画时长（毫秒）"),("SubMenuAnimationSpeed","子菜单动画时长（毫秒）"),
            ("DragHideDelay","拖出菜单后隐藏延时（毫秒）"),("MainMenuScrollSpeed","主菜单自动滚动速度（1–20）"),("SubMenuScrollSpeed","子菜单自动滚动速度（1–20）"),
        ]{
            if !visible(key,label)||!self.settings.enabled(key){continue;}
            let value=match self.settings.value(key){Some(SettingValue::Int(v))=>v.to_string(),Some(SettingValue::Text(v))=>v,_=>continue};
            panel=panel.child(div().flex().items_center().gap_2().child(div().flex_1().overflow_hidden().child(format!("{label}：{value}")))
                .child(settings_control(format!("advanced-edit-{key}"),"编辑",false,cx.listener(move|this,_,window,cx|{
                    let value=match this.settings.value(key){Some(SettingValue::Int(v))=>v.to_string(),Some(SettingValue::Text(v))=>v,_=>return};
                    let input=cx.new(|cx|InputState::new(window,cx));
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                })))
                .child(settings_control(format!("advanced-reset-{key}"),"默认",false,cx.listener(move|this,_,_,cx|{this.settings.reset(key);this.update_theme();this.persist();cx.notify();}))));
        }
        for (key,label) in [("MainMenuAnimation","主菜单动画"),("SubMenuAnimation","子菜单动画")]{
            if !visible(key,label){continue;}
            let mut choices=div().flex().flex_wrap().gap_1();
            for (value,name) in [(-1,"系统"),(0,"不播放"),(1,"淡入"),(2,"滑入"),(3,"随机")]{
                choices=choices.child(settings_control(format!("{key}-{value}"),name,self.settings.integer(key,-1)==value,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int(value),cx))));
            }
            panel=panel.child(div().child(self.settings.ui_text(label))).child(choices);
        }
        if visible("ScrollType","程序子菜单布局"){
        let mut scrolling=div().flex().flex_wrap().gap_1();
        for (value,label) in [(0,"单列滚动"),(1,"多列"),(2,"自动")]{scrolling=scrolling.child(settings_control(format!("scroll-type-{value}"),label,self.settings.integer("ScrollType",1)==value,cx.listener(move|this,_,_,cx|this.set("ScrollType",SettingValue::Int(value),cx))));}
        panel=panel.child(self.settings.ui_text("程序子菜单布局")).child(scrolling);
        }
        if visible("JumplistKeys","跳转列表助记键")&&self.settings.enabled("JumplistKeys"){
            let mut row=div().flex().gap_1().flex_wrap();
            for (i,label) in [(0,"选中"),(1,"启动"),(2,"打开跳转列表")]{
                row=row.child(settings_control(format!("jump-key-{i}"),label,self.settings.integer("JumplistKeys",0)==i,cx.listener(move|this,_,_,cx|this.set("JumplistKeys",SettingValue::Int(i),cx))));
            }
            panel=panel.child(div().child(self.settings.ui_text("跳转列表助记键"))).child(row);
        }
        if group("Sounds"){
        for (key,label) in [("SoundMain","打开开始菜单"),("SoundPopup","展开子菜单"),("SoundCommand","执行命令"),("SoundDrop","拖放项目")]{
            let value=self.settings.text(key).unwrap_or_default();
            panel=panel.child(div().flex().gap_2().items_center().justify_between().child(div().flex_1().overflow_hidden().child(format!("{label}：{value}")))
                .child(settings_control(format!("sound-edit-{key}"),"编辑",false,cx.listener(move|this,_,window,cx|{
                    let value=this.settings.text(key).unwrap_or_default();
                    let input=cx.new(|cx|InputState::new(window,cx));
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                })))
                .child(settings_control(format!("sound-preview-{key}"),"试听",false,cx.listener(move|this,_,_,_|crate::menu_sound::play(&this.settings,key)))));
        }
        }
        if group("SearchBoxSettings")||group("Basic"){
        let mut modes=div().flex().gap_2();
        for (value,label) in [(0,"隐藏"),(1,"普通"),(2,"Tab 激活")]{
            modes=modes.child(settings_control(format!("searchbox-{value}"),label,self.settings.integer("SearchBox",1)==value,cx.listener(move|this,_,_,cx|this.set("SearchBox",SettingValue::Int(value),cx))));
        }
        panel=panel.child(modes);
        let custom=self.settings.boolean("SearchHint",false);
        panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text("自定义搜索提示"))
            .child(settings_control("search-hint-toggle",if custom{"开启"}else{"关闭"},custom,cx.listener(move|this,_,_,cx|this.set("SearchHint",SettingValue::Bool(!custom),cx))))
            .when(custom,|row|row.child(settings_control("search-hint-edit",self.settings.ui_text("编辑提示"),false,cx.listener(|this,_,window,cx|{
                let value=this.settings.text("SearchHintText").unwrap_or_default();
                let input=cx.new(|cx|InputState::new(window,cx));
                input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                this.navigate(Page::EditSetting("SearchHintText".into(),"搜索提示".into(),input),cx);
            })))));
        if self.settings.style()!=MenuStyle::Win7{
            panel=panel.child(settings_control("search-files-command",self.settings.ui_text("编辑搜索文件命令"),false,cx.listener(|this,_,window,cx|{
                let value=this.settings.text("SearchFilesCommand").unwrap_or_default();
                let input=cx.new(|cx|InputState::new(window,cx));
                input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                this.navigate(Page::EditSetting("SearchFilesCommand".into(),"搜索文件命令".into(),input),cx);
            })));
            for (key,label,default) in [("SearchResults","每类初始结果数",5),("SearchResultsMax","展开类别结果数",20)]{
                let value=self.settings.integer(key,default).clamp(0,100);
                panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label)).child(div().flex().items_center().gap_2()
                    .child(settings_control(format!("{key}-less"),"−",false,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int((value-1).max(0)),cx))))
                    .child(value.to_string())
                    .child(settings_control(format!("{key}-more"),"+",false,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int((value+1).min(100)),cx))))));
            }
        }
        }
        if (group("MainMenu")||group("Basic"))&&self.settings.style()==MenuStyle::Win7{
            let mut modes=div().flex().flex_wrap().gap_1();
            for value in 0..=8{
                let name=commands::shutdown_button(value).map(power_label).unwrap_or("仅展开");
                modes=modes.child(settings_control(format!("shutdown-mode-{value}"),name,self.settings.integer("ShutdownCommand",1)==value,cx.listener(move|this,_,_,cx|this.set("ShutdownCommand",SettingValue::Int(value),cx))));
            }
            panel=panel.child(div().text_lg().child(self.settings.ui_text("电源主按钮"))).child(modes)
                .child(settings_control("edit-power-list",self.settings.ui_text("编辑电源子菜单命令"),false,cx.listener(|this,_,window,cx|{
                    let input=cx.new(|cx|InputState::new(window,cx).placeholder("留空显示全部，或用逗号分隔命令名"));
                    let value=this.settings.text("ShutdownW7").unwrap_or_default();input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting("ShutdownW7".into(),"允许显示的电源命令".into(),input),cx);
                })));
        }
        if group("MainMenu")||group("Basic"){
        panel=panel.child(div().child(self.settings.ui_text("固定项来源")));
        panel=panel.child(div().flex().gap_2().child(settings_control("fast-pins",self.settings.ui_text("用户开始菜单"),self.settings.integer("PinnedPrograms",1)==0,cx.listener(|this,_,_,cx|this.set("PinnedPrograms",SettingValue::Int(0),cx))))
            .child(settings_control("dedicated-pins",self.settings.ui_text("独立固定目录"),self.settings.integer("PinnedPrograms",1)==1,cx.listener(|this,_,_,cx|this.set("PinnedPrograms",SettingValue::Int(1),cx)))));
        if self.settings.pinned_mode()==ruststart::openshell::menu_history::PinnedMode::DedicatedFolder{
            let value=self.settings.text("PinnedItemsPath").unwrap_or_default();
            panel=panel.child(div().flex().items_center().gap_2().child(div().flex_1().overflow_hidden().child(value))
                .child(settings_control("edit-pin-dir",self.settings.ui_text("更改固定目录"),false,cx.listener(|this,_,window,cx|{
                    let value=this.settings.text("PinnedItemsPath").unwrap_or_default();let input=cx.new(|cx|InputState::new(window,cx));
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting("PinnedItemsPath".into(),"RustStart 独立固定目录".into(),input),cx);
                })))
                .child(settings_control("reset-pin-dir",self.settings.ui_text("恢复默认"),false,cx.listener(|this,_,_,cx|{
                    this.settings.reset("PinnedItemsPath");this.persist();this.restart_watch(cx);this.refresh(cx);
                }))));
        }
        }
        for (key,label) in [("EnableGlass","启用玻璃模糊"),("EnableTouch","触摸设备增大菜单点击目标"),("EnableAccessibility","菜单无障碍事件通知"),("AllProgramsMetro","显示应用文件夹"),("FoldersFirst","文件夹优先"),("ExpandFolderLinks","展开文件夹快捷方式"),("MainSortOnce","主菜单初次排序后保留顺序"),("HighlightNew","突出显示新安装的程序"),("HighlightNewApps","突出显示新安装的应用"),("RecentProgsTop","最近程序置顶"),("RecentSortName","最近程序按名称排序"),("MainSortZA","主菜单倒序"),("NumericSort","数字自然排序"),("MoreResults","显示更多搜索结果"),("SearchSelect","唤起时选中搜索框"),("SearchTrack","常用程序优先排序"),("SearchPrograms","搜索程序"),("SearchAutoComplete","输入路径时自动补全"),("SearchPath","搜索 PATH 中的程序"),("SearchFiles","搜索文件"),("SearchContents","搜索文件内容"),("SearchInternet","显示互联网搜索入口"),("SearchCategories","按 Windows 库分类文件"),("SearchMetroSettings","搜索现代设置"),("SearchKeywords","搜索系统设置关键词"),("SearchMetroApps","搜索打包应用"),("SearchSubWord","匹配词内文本"),("EnableContextMenu","右键菜单"),("ShowNewFolder","右键新建文件夹/快捷方式"),("EnableDragDrop","拖放排序"),("EnableJumplists","跳转列表"),("Update","启动时检查更新"),("EnableAccelerators","菜单访问键"),("AltAccelerators","仅 Alt 激活访问键"),("RecentMetroApps","最近/常用中显示打包应用")]{
            if !visible(key,label){continue;}
            let enabled=self.settings.boolean(key,true);
            let available=self.settings.enabled(key);
            let mut row=div().w_full().flex().items_center().justify_between().child(self.settings.ui_text(label));
            if available{
                row=row.child(settings_control(format!("setting-{key}"),if enabled{"开启"}else{"关闭"},enabled,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Bool(!enabled),cx))));
            }else{
                row=row.child(div().text_sm().text_color(rgb(0xa7b7c0)).child(if self.settings.locked(key){"策略锁定"}else{"依赖项未开启"}));
            }
            panel=panel.child(row);
        }
        for (key,label,default,min,max,step) in [("SmallIconSize","小图标尺寸",24,12,64,4),("LargeIconSize","大图标尺寸",34,12,64,4),("MaxRecentDocuments","最近文档数量",15,0,100,1),("MaxRecentPrograms","最近程序数量",10,1,40,1)]{
            if !visible(key,label)&&!(key=="MaxRecentDocuments"&&self.settings.style()==MenuStyle::Win7&&group("MainMenu")){continue;}
            let value=self.settings.integer(key,default);let value=if value<0{default}else{value};
            panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label)).child(div().flex().items_center().gap_2()
                .child(settings_control(format!("{key}-less"),"−",false,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int((value-step).max(min)),cx))))
                .child(value.to_string())
                .child(settings_control(format!("{key}-more"),"+",false,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int((value+step).min(max)),cx))))
                .child(settings_control(format!("{key}-default"),"默认",false,cx.listener(move|this,_,_,cx|{this.settings.reset(key);this.persist();cx.notify();})))));
        }
        if group("MainMenu")||group("Basic"){
        panel=panel.child(settings_control("reset-pin-order",self.settings.ui_text("恢复固定项自动排序"),false,cx.listener(|this,_,_,cx|{
            this.settings.order.remove("pinned");this.persist();this.refresh(cx);
        })));
        }
        if group("SpecialItems")||group("MainMenu")||group("Basic"){
        let mut recent_sort=div().flex().gap_2();
        for (value,label) in [(0,"名称"),(1,"文件类型"),(2,"日期（最近优先）")]{
            recent_sort=recent_sort.child(settings_control(format!("doc-sort-{value}"),label,self.settings.integer("SortRecentDocuments",0)==value,cx.listener(move|this,_,_,cx|this.set("SortRecentDocuments",SettingValue::Int(value),cx))));
        }
        panel=panel.child(div().text_lg().child(self.settings.ui_text("最近文档排序"))).child(recent_sort);
        }
        if group("MainMenu")||group("Basic"){
        panel=panel.child(div().text_lg().child(self.settings.ui_text("最近使用"))).child(div().flex().gap_2()
            .child(settings_control("recent-off",self.settings.ui_text("不显示"),self.settings.integer("RecentPrograms",1)==0,cx.listener(|this,_,_,cx|this.set("RecentPrograms",SettingValue::Int(0),cx))))
            .child(settings_control("recent-on",self.settings.ui_text("最近启动"),self.settings.integer("RecentPrograms",1)==1,cx.listener(|this,_,_,cx|this.set("RecentPrograms",SettingValue::Int(1),cx))))
            .child(settings_control("recent-clear",self.settings.ui_text("清空历史"),false,cx.listener(|this,_,_,cx|this.clear_recent(cx)))));
        let mut keys=div().flex().gap_2();
        for (value,label) in [(0,"无访问键"),(1,"名称访问键"),(2,"显示数字键"),(3,"隐藏数字键")]{
            keys=keys.child(settings_control(format!("recent-keys-{value}"),label,self.settings.integer("RecentProgKeys",3)==value,cx.listener(move|this,_,_,cx|this.set("RecentProgKeys",SettingValue::Int(value),cx))));
        }
        panel=panel.child(div().text_sm().child(self.settings.ui_text("最近程序访问键"))).child(keys);
        panel=panel.child(settings_control("frequent-programs",self.settings.ui_text("常用程序（Windows 使用记录）"),self.settings.integer("RecentPrograms",1)==2,cx.listener(|this,_,_,cx|this.set("RecentPrograms",SettingValue::Int(2),cx))));
        }
        if self.settings.style()!=MenuStyle::Win7&&(group("SpecialItems")||group("Basic")){
            for (key,label) in [
                ("Computer","此电脑"),("Favorites","收藏夹"),("Documents","最近文档"),("UserFiles","用户文件"),("UserDocuments","文档"),
                ("UserPictures","图片"),("ControlPanel","控制面板"),("Network","网络"),("Printers","打印机"),("Shutdown","关机菜单"),
            ]{
                let mut choices=div().flex().flex_wrap().gap_1();
                for (value,name) in [(0,"不显示"),(1,"链接"),(2,"展开为菜单")]{
                    choices=choices.child(settings_control(format!("special-{key}-{value}"),self.settings.ui_text(name),self.settings.integer(key,1)==value,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Int(value),cx))));
                }
                panel=panel.child(div().flex().items_center().justify_between().gap_1().child(self.settings.ui_text(label)).child(choices));
            }
            for (key,label) in [("ControlPanelCategories","控制面板类别视图"),("LogOff","显示注销"),("Undock","显示断开扩展坞"),("Search","显示搜索菜单"),("ShowAppsMenu","显示打包应用"),("Help","显示帮助"),("Run","显示运行")]{
                if !visible(key,label)||!self.settings.enabled(key){continue;}
                let enabled=self.settings.boolean(key,false);
                panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label))
                    .child(settings_control(format!("special-{key}"),self.settings.ui_text(if enabled{"开启"}else{"关闭"}),enabled,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Bool(!enabled),cx)))));
            }
        }
        if group("CustomMenu"){
        panel=panel.child(settings_control("customize",self.settings.ui_text("自定义菜单"),false,cx.listener(|this,_,window,cx|{
            let key=match this.settings.style(){MenuStyle::Classic1=>"MenuItems1",MenuStyle::Classic2=>"MenuItems2",MenuStyle::Win7=>"MenuItems7"};
            let text=this.settings.text(key).unwrap_or_default();
            let editor=cx.new(|cx|TextareaState::new(window,cx).rows(13).default_value(text));
            this.navigate(Page::Customize(key.to_owned(),editor),cx);
        })));
        }
        if group("Basic"){
        panel=panel.child(settings_control("backup-settings",self.settings.ui_text("导入 / 导出 Open-Shell XML 设置"),false,cx.listener(|this,_,window,cx|{
            let path=runtime_settings::settings_path().map(|p|p.with_file_name("start-menu-backup.xml").to_string_lossy().into_owned()).unwrap_or_default();
            let field=cx.new(|cx|InputState::new(window,cx).placeholder("XML 文件完整路径"));
            field.update(cx,|state,cx|state.set_value(path.as_str(),window,cx));
            this.backup_notice=None;this.navigate(Page::Backup(field),cx);
        })));
        panel=panel.child(div().flex().gap_2().child(settings_control("open-settings-file",self.settings.ui_text("打开配置文件"),false,cx.listener(|this,_,_,cx|{
            this.persist();if let Ok(path)=runtime_settings::settings_path(){this.launch(&path.to_string_lossy(),None,false,cx);}
        }))).child(settings_control("reload-settings",self.settings.ui_text("重新读取配置"),false,cx.listener(|this,_,_,cx|{
            match runtime_settings::load(){Ok(settings)=>{this.settings=settings;this.save_allowed=true;this.update_theme();
                if let Some(h)=&this.hook{h.configure(&this.settings);}
                this.restart_watch(cx);this.refresh(cx);},Err(e)=>this.error=Some(e.to_string())}cx.notify();
        }))).child(settings_control("reset-layout",self.settings.ui_text("恢复菜单布局"),false,cx.listener(|this,_,_,cx|{
            for key in ["MenuStyle","MenuItems1","MenuItems2","MenuItems7"]{this.settings.reset(key);}this.persist();this.refresh(cx);
        }))));
        }
        if group("Language"){
        let language=self.settings.text("Language").unwrap_or_default();
        panel=panel.child(div().text_lg().child(self.settings.ui_text("自定义菜单翻译")))
            .child(div().flex().items_center().gap_2().child(if language.is_empty(){"zh-CN".to_string()}else{language})
                .child(settings_control("language-edit",self.settings.ui_text("语言代码"),false,cx.listener(|this,_,window,cx|{
                    let value=this.settings.text("Language").unwrap_or_default();
                    let field=cx.new(|cx|InputState::new(window,cx).placeholder("zh-CN / en-US"));
                    field.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));
                    this.navigate(Page::EditSetting("Language".into(),"翻译文件语言代码".into(),field),cx);
                })))
                .child(settings_control("language-folder",self.settings.ui_text("打开配置目录"),false,cx.listener(|this,_,_,cx|{
                    if let Ok(dir)=ruststart::config_dir(){this.launch(&dir.to_string_lossy(),None,false,cx);}
                }))));
        panel=panel.child(div().text_lg().child(self.settings.ui_text("版本更新")))
            .child(div().flex().items_center().gap_2().child(concat!("当前版本 ",env!("CARGO_PKG_VERSION")))
                .child(settings_control("check-updates",self.settings.ui_text("检查更新"),false,cx.listener(|this,_,_,cx|this.check_updates(true,cx)))))
            .when_some(self.update_status.clone(),|d,status|d.child(status))
            .when_some(self.update_available.as_ref().map(|u|u.url.clone()),|d,url|
                d.child(settings_control("download-update",self.settings.ui_text("打开正式版本页面"),false,cx.listener(move|this,_,_,cx|this.launch(&url,None,false,cx)))))
            .when(!self.update_checking&&self.update_available.as_ref().is_some_and(|u|u.installable)&&crate::update_port::installable_here(),|d|
                d.child(settings_control("install-update",self.settings.ui_text("下载、校验并安装更新（将重启 RustStart）"),true,cx.listener(|this,_,_,cx|this.install_update(cx)))));
        }
        if group("Basic"){
        let logging=self.settings.log_categories!=0;
        panel=panel.child(div().text_lg().child(self.settings.ui_text("诊断"))).child(div().flex().items_center().gap_2()
            .child(settings_control("diagnostic-toggle",if logging{"停止诊断记录"}else{"开启诊断记录"},logging,cx.listener(move|this,_,_,cx|{
                this.settings.log_categories=if logging{0}else{diagnostics::ALL};this.persist();cx.notify();
            })))
            .child(settings_control("diagnostics-open",self.settings.ui_text("打开诊断日志"),false,cx.listener(|this,_,_,cx|{
                match diagnostics::path(){
                    Ok(path) if path.is_file()=>this.launch(&path.to_string_lossy(),None,false,cx),
                    _=>{this.error=Some("尚无诊断日志".into());cx.notify();}
                }
            }))));
        }
        for (key,label) in [("OpenPrograms","启动时展开全部程序"),("HideProgramsMetro","隐藏程序列表中的打包应用"),("RemoteShutdown","远程会话显示关机"),("EnableExit","允许退出开始菜单")]{
            if !visible(key,label){continue;}
            let active=self.settings.boolean(key,false);
            panel=panel.child(div().flex().items_center().justify_between().child(self.settings.ui_text(label))
                .child(settings_control(format!("source-{key}"),if active{"☑ 已启用"}else{"☐ 未启用"},active,cx.listener(move|this,_,_,cx|this.set(key,SettingValue::Bool(!active),cx)))));
        }
        for (key,label,default,min,max) in [("MaxJumplists","跳转列表项目数",10,1,50),("OverrideDPI","覆盖 DPI（0=系统）",0,0,480)]{
            if !visible(key,label){continue;}
            let value=self.settings.integer(key,default);
            panel=panel.child(div().flex().items_center().justify_between().child(format!("{label}：{value}"))
                .child(settings_control(format!("source-{key}-edit"),"编辑",false,cx.listener(move|this,_,window,cx|{
                    let input=cx.new(|cx|InputState::new(window,cx));let value=this.settings.integer(key,default).clamp(min,max).to_string();
                    input.update(cx,|state,cx|state.set_value(value.as_str(),window,cx));this.navigate(Page::EditSetting(key.into(),label.into(),input),cx);
                }))));
        }
        // The complete source declaration inventory is visible, but a
        // configuration without an implemented behavior is never a dead switch.
        if self.settings_all&&(group("Metro")||group("WindowsMenu")){
            for d in ruststart::openshell::catalog::settings().iter().filter(|d|matches!(source_group(&d.group),"Metro"|"WindowsMenu")&&d.kind!="GROUP"&&d.kind!="RADIO"&&group(source_group(&d.group))){
                if d.declaration.contains("FLAG_HIDDEN"){continue;}
                let name=ruststart::openshell::catalog::setting_label(d);
                panel=panel.child(div().flex().justify_between().text_color(rgb(0x737373)).child(name).child("尚未移植"));
            }
        }
        panel.into_any_element()
    }
}
impl Render for Menu {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let dpi=(window.scale_factor()*96.).round()as u32;
        if self.skin_dpi!=dpi{self.skin_dpi=dpi;self.update_theme();}
        let hint=if self.settings.boolean("SearchHint",false){self.settings.text("SearchHintText").unwrap_or_default()}else{self.settings.ui_text("搜索程序、文件或设置")};
        if self.search_hint!=hint{
            self.search_hint=hint.clone();let search=self.search.clone();
            window.defer(cx,move|window,cx|search.update(cx,|state,cx|state.set_placeholder(hint,window,cx)));
        }
        let height:f32=window.bounds().size.height.into();
        self.search_view_rows=((height-140.)/40.).floor().max(3.) as usize;
        let settings_dialog=matches!(self.page,Page::Settings|Page::EditSetting(..)|Page::Backup(..)|Page::Customize(..));
        if self.settings_dialog!=settings_dialog{
            self.settings_dialog=settings_dialog;
            if let Ok(handle)=HasWindowHandle::window_handle(&*window){
                if let RawWindowHandle::Win32(h)=handle.as_raw(){
                    let hwnd=HWND(h.hwnd.get() as *mut _);
                    use windows::Win32::{Foundation::RECT,Graphics::Gdi::{MonitorFromWindow,GetMonitorInfoW,MONITORINFO,MONITOR_DEFAULTTONEAREST},UI::WindowsAndMessaging::{GetWindowRect,SetWindowPos,SWP_NOZORDER,SWP_NOACTIVATE}};
                    if settings_dialog{
                        let mut old=RECT::default();
                        if unsafe{GetWindowRect(hwnd,&mut old)}.is_ok(){self.settings_old_rect=Some(old);}
                        let mut info=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>()as u32,..Default::default()};
                        if unsafe{GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&mut info)}.as_bool(){
                            let work=info.rcWork;let scale=window.scale_factor();
                            let w=((760.*scale)as i32).min(work.right-work.left);let h=((560.*scale)as i32).min(work.bottom-work.top);
                            let _=unsafe{SetWindowPos(hwnd,None,work.left+(work.right-work.left-w)/2,work.top+(work.bottom-work.top-h)/2,w,h,SWP_NOZORDER|SWP_NOACTIVATE)};
                        }
                    }else if let Some(r)=self.settings_old_rect.take(){
                        let _=unsafe{SetWindowPos(hwnd,None,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOZORDER|SWP_NOACTIVATE)};
                    }
                }
            }
        }
        let glass=!settings_dialog&&self.settings.boolean("EnableGlass",true);
        if self.glass_state!=Some(glass){window.set_background_appearance(if glass{WindowBackgroundAppearance::Blurred}else{WindowBackgroundAppearance::Opaque});self.glass_state=Some(glass);}
        let query=self.search.read(cx).value().to_string();let searching=self.settings.integer("SearchBox",1)!=0&&!query.trim().is_empty()&&!matches!(self.page,Page::Settings|Page::Rename(_,_)|Page::CreateItem(_,_,_)|Page::Recycle(_)|Page::EditSetting(_,_,_)|Page::Backup(_)|Page::Customize(_, _));
        let layout=self.settings.menu();
        self.rows.borrow_mut().clear();
        let columns_mode=!searching&&layout.style!=MenuStyle::Classic1&&(matches!(self.page,Page::Home)||self.inline_programs());
        let mut body=div().id("menu-body").flex_1().min_h(px(0.)).when(!columns_mode,|d|d.track_scroll(&self.scroll).overflow_y_scroll()).when(columns_mode,|d|d.overflow_hidden())
            .on_scroll(cx.listener(|this,_,_,cx|{this.root_hover_epoch=this.root_hover_epoch.wrapping_add(1);this.root_hover=None;this.hover_tip=None;cx.notify();}));
        if searching{
            let autocomplete=self.settings.boolean("SearchAutoComplete",true)&&search_match::autocomplete_path(&query).is_some();
            let sections=self.result_sections(cx);
            let empty=sections.is_empty();
            let mut index=0usize;
            let mut list=div().flex().flex_col().gap_1().p_2();
            for section in sections{
                let category=section.category;
                let expanded=self.search_expanded==Some(category);
                let mut heading=div().flex().items_center().justify_between().px_2().py_1().text_sm().child(if autocomplete{"路径补全（Tab 补全，Enter 打开）".into()}else{category.label(&self.catalog.search_scopes)});
                if section.total>section.entries.len()||expanded{
                    heading=heading.child(control(format!("category-{category:?}"),if expanded{"收起".into()}else{format!("展开（{}）",section.total)},expanded,cx.listener(move|this,_,_,cx|{
                        this.search_expanded=if expanded{None}else{Some(category)};this.selected=0;this.scroll.set_offset(point(px(0.),px(0.)));cx.notify();
                    })));
                }
                list=list.child(heading);
                for entry in &section.entries{
                let target=entry.target.clone();let name=entry.name.clone();let selected=index==self.selected;
                let id=format!("result-{index}-{}",entry.target);
                let (focus,anchor)=self.row_focus(&id,0,RowAction::Search(entry.clone()),cx);
                let mut row=div().id(SharedString::from(id)).role(Role::MenuItem).aria_label(name.clone()).aria_selected(selected).track_focus(&focus).anchor_scroll(Some(anchor)).focus(|s|s.bg(rgba(0x527a85cc))).rounded_md().px_3().py_2().flex().items_center().gap_3().cursor_pointer()
                    .bg(rgba(if selected{0x426d768c}else{0x00000000})).hover(|s|s.bg(rgba(0x47636a8c)));
                if let Some(path)=self.icon_queue.entry(entry){row=row.child(img(path).size(px(26.)));}
                row=row.when(self.settings.rtl(),|d|d.flex_row_reverse().text_right()).child(div().flex_1().text_sm().child(name)).child(div().text_xs().text_color(rgb(0xb6cbd2)).child(match entry.kind{Kind::App=>"应用",Kind::File=>"文件",Kind::Setting=>"设置"}))
                    .on_click(cx.listener(move|this,_,_,cx|this.launch(&target,None,false,cx)));
                list=list.child(row);index+=1;
                }
            }
            if self.searching{list=list.child(if autocomplete{"正在读取路径…"}else{"正在搜索 Windows 索引…"});}
            if let Some(warning)=&self.search_warning{list=list.child(div().text_xs().text_color(rgb(0xc4ada0)).child(warning.clone()));}
            if !autocomplete&&self.settings.boolean("SearchFiles",true)&&self.settings.boolean("MoreResults",true){
                let query=query.clone();list=list.child(control("full-search",self.settings.ui_text("在 Windows 搜索中查看全部结果"),false,cx.listener(move|this,_,_,cx|this.launch(&shell_port::search_uri(&query),None,false,cx))));
            }
            if !autocomplete&&!self.searching&&self.settings.boolean("SearchInternet",true){
                let query=query.clone();
                let label=self.settings.translations.find("Menu.SearchInternet").unwrap_or("搜索互联网").to_owned();
                list=list.child(control("internet-search",label,false,cx.listener(move|this,_,_,cx|this.internet_search(&query,cx))));
            }
            if empty&&!self.searching {list=list.child(self.settings.ui_text("没有匹配的应用或文件"));}
            body=body.child(list);
        }else{
            let inline_programs=self.inline_programs();
            match &self.page{
                Page::Home|Page::Programs if matches!(self.page,Page::Home)||inline_programs=>{
                    let recent=if self.settings.integer("RecentPrograms",1)==0||layout.no_implicit_recent{Vec::new()}else{self.recent()};
                    let top=self.settings.boolean("RecentProgsTop",false);
                    let mut content=div().id("root-program-list").flex().flex_col().min_h(px(0.)).when(columns_mode,|d|d.flex_1().overflow_y_scroll().track_scroll(&self.scroll)).when(!columns_mode,|d|d.flex_none());
                    if inline_programs{
                        content=content.child(self.program_tree(cx));
                    }else{
                        if top{for (i,n) in recent.iter().enumerate(){content=content.child(self.node_row(n,false,format!("recent-{i}"),false,cx));}}
                        let mut pins=div().id("pin-list").w_full().flex().flex_col().min_h(px(18.));
                        for (i,n) in self.catalog.pinned.iter().enumerate(){pins=pins.child(self.node_row(n,true,format!("pin-{i}"),false,cx));}
                        if self.settings.boolean("EnableDragDrop",true){pins=pins.on_drop(cx.listener(|this,drag:&DragItem,_,cx|{if !drag.pinned{this.pin_change(drag.node.clone(),false,cx);}})).on_drop(cx.listener(|this,drag:&ExternalPaths,_,cx|this.pin_paths(drag.paths().to_vec(),cx)));}
                        content=content.child(pins);
                        if !top&&!recent.is_empty(){
                            if !self.catalog.pinned.is_empty(){content=content.child(div().h(px(1.)).my_1().bg(rgba((self.theme.text<<8)|0x33)));}
                            for (i,n) in recent.iter().enumerate(){content=content.child(self.node_row(n,false,format!("recent-{i}"),false,cx));}
                        }
                    }
                    let mut left=div().flex().flex_col().min_w(px(0.)).min_h(px(0.)).when(columns_mode,|d|d.flex_1()).when(!columns_mode,|d|d.w_full().flex_none())
                        .when(!columns_mode&&self.theme.user_image_size>0,|d|d.child(self.user_portrait(cx))).child(content);
                    let right_width=menu_behavior::secondary_width(&self.settings,self.theme.font_size.unwrap_or(12.));
                    let column_style=|column:usize|div().id(SharedString::from(format!("root-column-{column}"))).w(px(right_width)).flex_none().flex().flex_col().min_h(px(0.)).overflow_y_scroll()
                        .pl(px(self.theme.secondary_padding[0]as f32)).pt(px(self.theme.secondary_padding[1]as f32)).pr(px(self.theme.secondary_padding[2]as f32)).pb(px(self.theme.secondary_padding[3]as f32))
                        .when_some(self.theme.secondary_font.clone(),|d,font|d.font_family(font)).when_some(self.theme.secondary_font_size,|d,size|d.text_size(px(size))).text_color(rgb(self.theme.secondary_text));
                    let mut extra=Vec::new();let mut column=0usize;
                    let mut search_placed=false;
                    for (i,item) in layout.items.iter().enumerate(){
                        if item.kind==ItemKind::ColumnBreak{
                            if layout.style!=MenuStyle::Classic1 {
                                column+=1;let mut col=column_style(column);
                                if column==1&&self.theme.user_image_size>0{col=col.child(self.user_portrait(cx));}
                                extra.push(col);
                            }else{left=left.child(div().h(px(1.)).my_1().bg(rgba((self.theme.text<<8)|0x33)));}
                            continue;
                        }
                        if item.kind==ItemKind::ColumnPadding{if column==0{continue;}else{let col=extra.pop().expect("column exists");extra.push(col.child(div().flex_1().min_h(px(0.))));continue;}}
                        if item.is_command("programs")&&!show_programs_for_style(&self.settings){continue;}
                        let row=if item.is_command("search_box"){
                            if self.settings.integer("SearchBox",1)==0{continue;}
                            search_placed=true;
                            div().flex_none().py_1().child(Input::new(&self.search)).into_any_element()
                        }else if inline_programs&&item.is_command("programs"){
                            div().id("close-program-tree").flex_none().px_2().py_1().cursor_pointer().child(self.settings.ui_text("‹ 返回"))
                                .on_click(cx.listener(|this,_,_,cx|this.back(cx))).into_any_element()
                        }else{self.command_row(item,format!("root-{i}"),column,cx)};
                        if column==0{left=left.child(row);}else{
                            let col=extra.pop().expect("column exists");extra.push(col.child(row));
                        }
                    }
                    if !search_placed&&self.settings.integer("SearchBox",1)!=0{left=left.child(Input::new(&self.search));}
                    let mut columns=div().id("root-columns").w_full().when(columns_mode,|d|d.h_full()).min_h(px(0.)).flex().when(self.settings.rtl(),|d|d.flex_row_reverse()).child(left);
                    for col in extra{columns=columns.child(col);}
                    body=body.child(columns);
                }
                Page::Home=>unreachable!("home layout guard"),
                Page::Programs|Page::Apps|Page::Recent|Page::Folder(_,_,_,_)=>{
                    let nodes=match &self.page{Page::Programs=>self.catalog.programs.clone(),Page::Apps=>self.catalog.apps.clone(),Page::Recent=>self.recent(),Page::Folder(_,nodes,_,_)=>nodes.clone(),_=>Vec::new()};
                    let mut list=div().flex().flex_col().p_2().gap_1();
                    if let Page::Folder(_,_,items,true)=&self.page{
                        for (i,item) in items.iter().enumerate(){list=list.child(self.command_row(item,format!("folder-command-{i}"),0,cx));}
                    }
                    for (i,n) in nodes.iter().enumerate(){list=list.child(self.node_row(n,false,format!("program-{i}"),false,cx));}
                    if let Page::Folder(_,_,items,false)=&self.page{
                        for (i,item) in items.iter().enumerate(){list=list.child(self.command_row(item,format!("folder-command-{i}"),0,cx));}
                    }
                    if matches!(self.page,Page::Programs)&&self.settings.boolean("AllProgramsMetro",true){list=list.child(control("packaged-apps",self.settings.ui_text("应用 ›"),false,cx.listener(|this,_,_,cx|this.navigate(Page::Apps,cx))));}
                    if nodes.is_empty(){list=list.child(if self.loading{"正在加载…"}else{"没有项目"});}
                    body=body.child(list);
                }
                Page::Commands(_,items)=>{body=body.child(div().flex().flex_col().p_2().children(items.iter().enumerate().map(|(i,item)|self.command_row(item,format!("submenu-{i}"),0,cx)).collect::<Vec<_>>()));}
                Page::Settings=>{body=body.child(self.settings_ui(cx));}
                Page::Rename(node,field)=>{
                    let node=node.clone();let field2=field.clone();
                    body=body.child(div().flex().flex_col().gap_3().p_3().child(node.name().to_owned()).child(Input::new(field))
                        .child(control("rename-confirm",self.settings.ui_text("确认重命名"),true,cx.listener(move|this,_,_,cx|{
                            let value=field2.read(cx).value().to_string();
                            this.execute_file_edit(node.clone(),shell_port::FileEdit::Rename(value),cx);
                        }))));
                }
                Page::CreateItem(directory,name,target)=>{
                    let directory=directory.clone();let name_field=name.clone();let target_field=target.clone();
                    body=body.child(div().flex().flex_col().gap_3().p_3().child(directory.to_string_lossy().into_owned())
                        .child(Input::new(name)).when_some(target.as_ref(),|d,t|d.child(Input::new(t)))
                        .child(control("create-item",self.settings.ui_text("创建"),true,cx.listener(move|this,_,_,cx|{
                            let name=name_field.read(cx).value().to_string();
                            let target=target_field.as_ref().map(|field|field.read(cx).value().to_string());
                            this.create_menu_item(directory.clone(),name,target,cx);
                        }))));
                }
                Page::Recycle(node)=>{
                    let node=node.clone();
                    body=body.child(div().flex().flex_col().gap_3().p_3().child(format!("将项目移到回收站：{}",node.name()))
                        .child(node.target().to_owned()).child(control("recycle-confirm",self.settings.ui_text("确认移到回收站"),true,cx.listener(move|this,_,_,cx|this.execute_file_edit(node.clone(),shell_port::FileEdit::Recycle,cx)))));
                }
                Page::EditSetting(key,title,field)=>{
                    let key=key.clone();let field2=field.clone();
                    body=body.child(div().flex().flex_col().gap_3().p_3().child(title.clone()).child(Input::new(field))
                        .child(control("edit-save",self.settings.ui_text("应用设置"),true,cx.listener(move|this,_,_,cx|{
                            let value=field2.read(cx).value().to_string();
                            if matches!(key.as_str(),"CSMHotkey"|"WSMHotkey"){
                                match ruststart::trigger::Hotkey::parse(&value){
                                    Ok(value)=>this.set(&key,SettingValue::Int(value),cx),
                                    Err(e)=>{this.error=Some(e);cx.notify();return;}
                                }
                            }else if matches!(this.settings.value(&key),Some(SettingValue::Int(_))){
                                match value.trim().parse::<i64>(){
                                    Ok(value)=>this.set(&key,SettingValue::Int(value),cx),
                                    Err(_)=>{this.error=Some("请输入有效整数".into());cx.notify();return;}
                                }
                            }else{this.set(&key,SettingValue::Text(value),cx);}
                            this.back(cx);
                        }))));
                }
                Page::Backup(field)=>{
                    let import=field.clone();let export=field.clone();
                    let mut panel=div().p_3().flex().flex_col().gap_3()
                        .child(self.settings.ui_text("支持 Open-Shell StartMenu XML 设置。导入会恢复备份中的菜单设置并重置缺省项，不涉及任务栏外观、应用固定记录和最近历史。"))
                        .child(Input::new(field))
                        .child(div().flex().gap_2()
                            .child(control("backup-export",self.settings.ui_text("导出至新文件"),false,cx.listener(move|this,_,_,cx|{
                                let path=std::path::PathBuf::from(export.read(cx).value().trim());
                                match settings_backup::save_file(&this.settings,&path){
                                    Ok(())=>{this.error=None;this.backup_notice=Some(format!("已导出：{}",path.display()));}
                                    Err(e)=>{this.backup_notice=None;this.error=Some(format!("导出失败（已有文件不会覆盖）：{e}"));}
                                }
                                cx.notify();
                            })))
                            .child(control("backup-import",self.settings.ui_text("确认导入并应用"),true,cx.listener(move|this,_,_,cx|{
                                let path=std::path::PathBuf::from(import.read(cx).value().trim());
                                match settings_backup::restore_file(&this.settings,&path){
                                    Ok((settings,ignored))=>{
                                        // Persist before changing the active configuration. An invalid local
                                        // settings file is never silently discarded by an import.
                                        if !this.save_allowed{this.error=Some("当前配置文件无效，请先备份并修复原配置文件".into());cx.notify();return;}
                                        match runtime_settings::save(&settings){
                                            Ok(())=>{this.settings=settings;this.error=None;this.backup_notice=Some(format!("已导入，忽略 {ignored} 个不适用或无效设置"));
                                                if let Some(h)=&this.hook{h.configure(&this.settings);}
                                                this.update_theme();this.restart_watch(cx);this.refresh(cx);}
                                            Err(e)=>this.error=Some(format!("无法保存导入的设置：{e}")),
                                        }
                                    }
                                    Err(e)=>{this.backup_notice=None;this.error=Some(e);}
                                }
                                cx.notify();
                            }))));
                    panel=panel.child(div().border_t_1().border_color(rgba(0xacc5cf33)).pt_3().flex().flex_col().gap_2()
                        .child(self.settings.ui_text("已安装的 Open-Shell 数据可单独迁移。导入仅合并用户设置和最近记录；固定项复制到 RustStart 默认独立目录，不覆盖现有文件。"))
                        .child(control("import-source-registry",self.settings.ui_text("导入 Open-Shell 用户设置及最近记录"),false,cx.listener(|this,_,_,cx|{
                            if !this.save_allowed{this.error=Some("当前配置不可写，请先修复".into());cx.notify();return;}
                            match ruststart::openshell::registry_policy::import_user(&this.settings){
                                Ok((settings,count))=>match runtime_settings::save(&settings){
                                    Ok(())=>{this.settings=settings;this.error=None;this.backup_notice=Some(format!("已合并 {count} 项源设置及最近记录"));
                                        if let Some(h)=&this.hook{h.configure(&this.settings);}this.update_theme();this.restart_watch(cx);this.refresh(cx);}
                                    Err(e)=>this.error=Some(e.to_string()),
                                },
                                Err(e)=>this.error=Some(e),
                            }cx.notify();
                        })))
                        .child(control("copy-source-pins",self.settings.ui_text("复制 Open-Shell 固定项（不覆盖）"),false,cx.listener(|this,_,_,cx|{
                            let task=cx.background_spawn(async{shell_port::migrate_source_pins()});
                            cx.spawn(async move|this,cx|{
                                let result=task.await;
                                let _=this.update(cx,|this,cx|{
                                    match result{
                                        Ok((copied,skipped))=>{this.error=None;this.backup_notice=Some(format!("已复制 {copied} 项，跳过 {skipped} 项。切换到默认独立固定目录查看。"));this.refresh(cx);}
                                        Err(e)=>this.error=Some(e),
                                    }cx.notify();
                                });
                            }).detach();
                        }))));
                    if let Some(notice)=&self.backup_notice{panel=panel.child(notice.clone());}
                    body=body.child(panel);
                }
                Page::Customize(key,editor)=>{
                    let key=key.clone();let editor=editor.clone();
                    let mut panel=div().p_3().flex().flex_col().gap_2();
                    let key_apply=key.clone();let editor_apply=editor.clone();
                    panel=panel.child(control("apply-layout",self.settings.ui_text("应用菜单"),true,cx.listener(move|this,_,_,cx|{
                        let text=editor_apply.read(cx).value().to_string();
                        if text.len()>256*1024||text.contains('\0'){this.error=Some("菜单配置过长或包含无效字符".into());cx.notify();return;}
                        this.set(&key_apply,SettingValue::Text(text),cx);
                        this.back(cx);
                    })));
                    if key.starts_with("SkinOptions"){
                        panel=panel.child(div().text_sm().child("编辑原始皮肤选项（每行 名称=值；布尔 1/0，也支持数字、文本、颜色及图片路径）。")).child(Textarea::new(&editor));
                    }else{
                        if self.menu_item_edit.is_none(){
                            panel=panel.child(settings_control("menu-raw-toggle",if self.menu_raw_visible{"返回菜单列表"}else{"高级：原始菜单文本"},false,cx.listener(|this,_,_,cx|{this.menu_raw_visible=!this.menu_raw_visible;cx.notify();})));
                        }
                        if self.menu_raw_visible{panel=panel.child(Textarea::new(&editor));}
                        else{panel=panel.child(self.menu_editor_ui(&key,&editor,cx));}
                    }
                    body=body.child(panel);
                }
                Page::Jumps(_,groups)=>{
                    let mut list=div().p_2().flex().flex_col().gap_2();
                    if groups.is_empty(){list=list.child(self.settings.ui_text("没有可用的最近或常用文档"));}
                    for (group,items) in groups{
                        list=list.child(div().text_lg().child(group.clone()));
                        for (i,item) in items.iter().enumerate(){
                            if item.kind==JumpKind::Separator{list=list.child(div().h(px(1.)).bg(rgba(0xc9d9e329)));continue;}
                            let open=item.clone();let row=item.clone();
                            let id=format!("jump-{group}-{i}");
                            let (focus,anchor)=self.row_focus(&id,0,RowAction::Jump(item.clone()),cx);
                            list=list.child(div().id(SharedString::from(id)).role(Role::Button).aria_label(item.label.clone()).track_focus(&focus).anchor_scroll(Some(anchor)).focus(|s|s.bg(rgba(0x527a85cc))).px_3().py_2().rounded_md().cursor_pointer().hover(|s|s.bg(rgba(0x47636a8c)))
                                .child(item.label.clone())
                                .on_click(cx.listener(move|this,_,_,cx|this.open_jump(open.clone(),cx)))
                                .on_mouse_down(MouseButton::Right,cx.listener(move|this,_,_,cx|{this.jump_context=Some(row.clone());cx.notify();})));
                        }
                    }
                    body=body.child(list);
                }
            }
        }
        let opacity=menu_behavior::opacity(&self.settings);
        self.load_icons(cx);
        let visible=self.rows.borrow().iter().map(|r|r.id.clone()).collect::<HashSet<_>>();
        self.row_handles.borrow_mut().retain(|id,_|visible.contains(id));
        let bitmap=if searching{self.theme.search_bitmap.as_ref().or(self.theme.main_bitmap.as_ref())}
            else if matches!(self.page,Page::Jumps(_, _)){self.theme.jump_bitmap.as_ref().or(self.theme.main_bitmap.as_ref())}
            else{self.theme.main_bitmap.as_ref()};
        let secondary_width=(layout.style!=MenuStyle::Classic1).then_some(menu_behavior::secondary_width(&self.settings,self.theme.font_size.unwrap_or(12.))+self.theme.padding[2]as f32);
        let background=if settings_dialog{None}else{self.skin_image.get(bitmap,window,secondary_width)};
        let (animation_opacity,animation_y)=if let Some((start,a))=self.animation{
            let elapsed=start.elapsed().as_millis() as u64;
            if elapsed<a.millis{window.request_animation_frame();a.visual(elapsed)}else{self.animation=None;(1.,0.)}
        }else{(1.,0.)};
        let mut shell=div().relative().top(px(animation_y)).opacity(animation_opacity).overflow_hidden().id("ruststart-menu").role(if matches!(self.page,Page::Settings|Page::Rename(..)|Page::CreateItem(..)|Page::Recycle(..)|Page::EditSetting(..)|Page::Backup(..)|Page::Customize(..)){Role::Group}else{Role::Menu}).aria_label(self.settings.ui_text("开始")).track_focus(&self.menu_focus).size_full().flex().flex_col().gap_1().pl(px(self.theme.padding[0]as f32)).pt(px(self.theme.padding[1]as f32)).pr(px(self.theme.padding[2]as f32)).pb(px(self.theme.padding[3]as f32))
            .bg(rgba(if background.is_some(){0}else{(menu_behavior::glass_color(&self.settings,self.theme.main)<<8)|opacity})).text_color(rgb(self.theme.text))
            .when_some(self.theme.font.clone(),|s,font|s.font_family(font)).when_some(self.theme.font_size,|s,size|s.text_size(px(size)))
            .capture_key_down(cx.listener(|this,event:&KeyDownEvent,window,cx|this.handle_menu_key(event,window,cx)))
            .on_mouse_down(MouseButton::Right,cx.listener(|this,_,_,cx|{if matches!(this.page,Page::Home|Page::Programs){this.root_context=!this.root_context;this.context=None;cx.notify();}}));
        if settings_dialog{
            shell=shell.bg(rgb(0xf5f5f5)).text_color(rgb(0x242424)).font_family("Segoe UI").text_size(px(12.)).p_3();
            if matches!(self.page,Page::Settings){
                shell=shell.child(div().text_base().font_weight(FontWeight::SEMIBOLD).child("RustStart 开始菜单设置")).child(self.settings_header(cx));
            }
        }
        if let Some(image)=background{shell=shell.child(img(ImageSource::Render(image)).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill));}
        if self.settings.style()!=MenuStyle::Win7&&matches!(self.page,Page::Home){
            if let Some(caption)=self.settings.text("MenuCaption").filter(|s|!s.trim().is_empty()){
                shell=shell.child(div().text_lg().child(caption));
            }
        }
        if !searching&&!matches!(self.page,Page::Home|Page::Settings)&&!self.inline_programs(){
            shell=shell.child(div().flex().items_center().gap_3().child(control("back",self.settings.ui_text("‹ 返回"),false,cx.listener(|this,_,_,cx|this.back(cx)))).child(div().text_lg().child(self.settings.ui_text(&self.page.title()))));
        }
        let external_search=self.settings.integer("SearchBox",1)!=0&&(searching||!matches!(self.page,Page::Home|Page::Settings|Page::Rename(_,_)|Page::CreateItem(_,_,_)|Page::Recycle(_)|Page::EditSetting(_,_,_)|Page::Customize(_, _)|Page::Backup(_))&&!self.inline_programs());
        let scrolling=self.scroll.max_offset().y>px(0.)&&!searching&&self.settings.style()!=MenuStyle::Win7&&!matches!(self.page,Page::Settings|Page::EditSetting(..)|Page::Customize(..)|Page::Backup(..)|Page::Rename(..)|Page::Recycle(..)|Page::CreateItem(..));
        if scrolling{
            shell=shell.child(div().id("main-scroll-up").w_full().text_center().cursor_pointer().child("⌃").on_hover(cx.listener(|this,over:&bool,_,cx|this.scroll_hover(false,*over,cx))).on_click(cx.listener(|this,_,_,cx|{scroll_step(&this.scroll,false,this.settings.integer("MainMenuScrollSpeed",3));cx.notify();})));
        }
        if matches!(self.page,Page::Settings){
            shell=shell.child(body.border_1().border_color(rgb(0xb0b0b0)).bg(rgb(0xffffff)))
                .child(div().flex_none().flex().items_center().gap_2()
                    .child(settings_control("source-homepage","Open-Shell 项目主页",false,cx.listener(|this,_,_,cx|if let Err(e)=shell_port::execute_command("https://github.com/Open-Shell/Open-Shell-Menu"){this.error=Some(e);cx.notify();})))
                    .child(div().flex_1())
                    .child(settings_control("settings-backup","备份…",false,cx.listener(|this,_,window,cx|this.open_backup(window,cx))))
                    .child(settings_control("settings-ok","确定",true,cx.listener(|this,_,_,cx|this.finish_settings(true,cx))))
                    .child(settings_control("settings-cancel","取消",false,cx.listener(|this,_,_,cx|this.finish_settings(false,cx)))));
        }else{shell=shell.child(body);}
        if external_search{shell=shell.child(Input::new(&self.search));}
        if scrolling{
            shell=shell.child(div().id("main-scroll-down").w_full().text_center().cursor_pointer().child("⌄").on_hover(cx.listener(|this,over:&bool,_,cx|this.scroll_hover(true,*over,cx))).on_click(cx.listener(|this,_,_,cx|{scroll_step(&this.scroll,true,this.settings.integer("MainMenuScrollSpeed",3));cx.notify();})));
        }
        if let Some((node,pinned))=&self.context{
            let cascade_context=self.settings.boolean("CascadingMenu",false);
            let expanded=!cascade_context||self.context_expanded.as_deref()==Some(node.target());
            let mut actions=div().rounded_lg().p_3().bg(rgba(0x253d47ee)).flex().flex_col().gap_2().child(div().text_sm().child(node.name().to_owned()));
            let n=node.clone();let pin=*pinned;
            if cascade_context{
                let target=node.target().to_owned();
                actions=actions.child(div().flex().gap_2().child(control("context-group",if expanded{"RustStart ⌄"}else{"RustStart ›"},expanded,cx.listener(move|this,_,_,cx|{
                    this.context_expanded=if expanded{None}else{Some(target.clone())};cx.notify();
                }))).child({let target=node.target().to_owned();control("context-native-group",self.settings.ui_text("系统操作"),false,cx.listener(move|this,_,_,cx|this.native_context(target.clone(),cx)))})
                    .child(control("context-group-close",self.settings.ui_text("关闭"),false,cx.listener(|this,_,_,cx|{this.context=None;this.context_expanded=None;cx.notify();}))));
            }
            if expanded{
            actions=actions.child(div().flex().flex_wrap().gap_2()
                .child(control("context-pin",if pin{"取消固定"}else{"固定到开始菜单"},false,cx.listener(move|this,_,_,cx|this.pin_change(n.clone(),pin,cx))))
                .child({let target=node.target().to_owned();control("context-admin",self.settings.ui_text("以管理员身份运行"),false,cx.listener(move|this,_,_,cx|this.launch(&target,None,true,cx)))})
                .child({let target=node.target().to_owned();control("context-location",self.settings.ui_text("打开文件位置"),false,cx.listener(move|this,_,_,cx|{if let Err(e)=shell_port::open_location(&target){this.error=Some(e);}cx.notify();}))})
                .child({let target=node.target().to_owned();control("context-properties",self.settings.ui_text("属性"),false,cx.listener(move|this,_,_,cx|{
                    if let Err(e)=shell_port::properties(&target){this.error=Some(e);}else{this.context=None;if let Some(h)=&this.hook{h.dismiss();}}cx.notify();
                }))})
                .child({let target=node.target().to_owned();control("context-native",self.settings.ui_text("更多系统操作"),false,cx.listener(move|this,_,_,cx|{
                    this.native_context(target.clone(),cx);
                }))})
                .child(control("context-close",self.settings.ui_text("关闭"),false,cx.listener(|this,_,_,cx|{this.context=None;cx.notify();}))));
            if self.recent().iter().any(|n|n.target().eq_ignore_ascii_case(node.target())){
                let n=node.clone();
                actions=actions.child(control("recent-remove",self.settings.ui_text("从最近使用移除"),false,cx.listener(move|this,_,_,cx|this.remove_recent(&n,cx))));
            }
            if self.settings.boolean("EnableDragDrop",true)&&!node.item.is_apps_folder{
                let target=node.target().to_owned();
                actions=actions.child(div().id("context-native-drag").px_3().py_2().rounded_md().cursor_pointer()
                    .bg(rgba(0x283c4966)).hover(|s|s.bg(rgba(0x426d7699)))
                    .child(self.settings.ui_text("按住拖到其他窗口（复制/链接）"))
                    .on_mouse_down(MouseButton::Left,cx.listener(move|this,_,_,cx|this.native_drag_out(target.clone(),cx))));
            }
            if shell_port::editable(node.target())&&self.settings.boolean("ShowNewFolder",true){
                let folder=node.clone();let link=node.clone();
                actions=actions.child(div().flex().gap_2()
                    .child(control("context-new-folder",self.settings.ui_text("新建文件夹"),false,cx.listener(move|this,_,window,cx|this.prepare_create_item(folder.clone(),false,window,cx))))
                    .child(control("context-new-link",self.settings.ui_text("新建快捷方式"),false,cx.listener(move|this,_,window,cx|this.prepare_create_item(link.clone(),true,window,cx)))));
            }
            if shell_port::editable(node.target()){
                let n=node.clone();let d=node.clone();
                actions=actions.child(div().flex().gap_2()
                    .child(control("context-rename",self.settings.ui_text("重命名"),false,cx.listener(move|this,_,window,cx|this.prepare_file_edit(n.clone(),true,window,cx))))
                    .child(control("context-recycle",self.settings.ui_text("移到回收站"),false,cx.listener(move|this,_,window,cx|this.prepare_file_edit(d.clone(),false,window,cx)))));
            }
            if self.settings.boolean("EnableJumplists",true)&&node.appid.is_some(){
                let n=node.clone();actions=actions.child(control("context-jumps",self.settings.ui_text("跳转列表 ›"),false,cx.listener(move|this,_,_,cx|this.show_jumps(n.clone(),cx))));
            }
            }
            shell=shell.child(actions);
        }
        if let Some(row)=&self.jump_context{
            let mut actions=div().p_2().rounded_md().bg(rgba(0x253d47ee)).flex().gap_2();
            if !matches!(row.kind,JumpKind::Tasks|JumpKind::Separator){
                for (op,label) in if !row.private{vec![(JumpEdit::Remove,"从列表移除")]}else if row.kind==JumpKind::Pinned{vec![(JumpEdit::Unpin,"取消固定")]}else{vec![(JumpEdit::Pin,"固定"),(JumpEdit::Remove,"从列表移除")]}{
                    let row=row.clone();actions=actions.child(control(format!("jump-action-{op:?}"),label,false,cx.listener(move|this,_,_,cx|{
                        let row=row.clone();let id=row.appid.clone();this.jump_context=None;
                        let title=this.page.title();let ticket=this.folder_ticket;
                        let task=cx.background_spawn(async move{shell_port::edit_jump(row,op)});
                        cx.spawn(async move|this,cx|{
                            let res=task.await;
                            let _=this.update(cx,|this,cx|{
                                match res{Ok(())=>if this.folder_ticket==ticket&&matches!(this.page,Page::Jumps(_, _)){this.load_jumps(id,title,cx);},Err(e)=>this.error=Some(e)}
                                cx.notify();
                            });
                        }).detach();
                    })));
                }
            }
            shell=shell.child(actions.child(control("jump-context-close",self.settings.ui_text("关闭"),false,cx.listener(|this,_,_,cx|{this.jump_context=None;cx.notify();}))));
        }
        if let Some(drop)=&self.pending_drop{
            let mut row=div().flex().gap_2();
            for (effect,label) in [(shell_port::DropEffect::Copy,"复制"),(shell_port::DropEffect::Move,"移动"),(shell_port::DropEffect::Link,"创建快捷方式")]{
                row=row.child(control(format!("drop-{effect:?}"),label,false,cx.listener(move|this,_,_,cx|this.finish_drop(effect,cx))));
            }
            shell=shell.child(div().rounded_md().p_3().bg(rgba(0x253d47ee)).flex().flex_col().gap_2()
                .child(format!("{} 个项目 → {}",drop.paths.len(),drop.destination.display()))
                .child(row.child(control("drop-cancel",self.settings.ui_text("取消"),false,cx.listener(|this,_,_,cx|{this.pending_drop=None;cx.notify();})))));
        }
        if let Some(power)=self.confirmation{
            shell=shell.child(div().p_3().rounded_md().bg(rgba(0x53443bee)).flex().items_center().justify_between().gap_2()
                .child(format!("确认{}？",power_action_label(&self.settings,power))).child(div().flex().gap_2()
                    .child(control("cancel-power",self.settings.ui_text("取消"),false,cx.listener(|this,_,_,cx|{this.confirmation=None;cx.notify();})))
                    .child(control("confirm-power",self.settings.ui_text("确认"),true,cx.listener(move|this,_,window,cx|{
                        this.confirmation=None;
                        if !shell_port::power_available(power,&this.settings){this.error=Some("当前 Windows 策略或会话不允许此电源操作".into());cx.notify();return;}
                        let hwnd=HasWindowHandle::window_handle(&*window).ok().and_then(|handle|match handle.as_raw(){RawWindowHandle::Win32(h)=>Some(HWND(h.hwnd.get() as *mut _)),_=>None});
                        if let Err(e)=shell_port::execute_power(power,hwnd,&this.settings){this.error=Some(e);}else if let Some(h)=&this.hook{h.dismiss();}
                        cx.notify();
                    })))));
        }
        if let Some(tip)=&self.hover_tip{
            shell=shell.child(div().absolute().bottom(px(48.)).left(px(12.)).right(px(12.)).px_3().py_2().rounded_md().bg(rgba(0x16252ef8)).text_color(rgb(0xeaf4f5)).text_xs().child(tip.clone()));
        }
        if let Some(warning)=self.catalog.warnings.first(){shell=shell.child(div().text_xs().text_color(rgb(0xc4ada0)).child(warning.clone()));}
        if let Some(error)=&self.error{shell=shell.child(div().text_sm().text_color(rgb(0xffb6a5)).child(error.clone()));}
        if let Some(status)=&self.hook_status{shell=shell.child(div().text_xs().text_color(rgb(0xb6cbd2)).child(status.clone()));}
        if self.root_context{
            shell=shell.child(div().absolute().bottom(px(8.)).right(px(8.)).border_1().border_color(rgb(self.theme.text)).bg(rgb(self.theme.submenu)).text_color(rgb(self.theme.submenu_text)).p_1().flex().flex_col()
                .when(self.settings.boolean("StartScreenShortcut",true),|row|row.child(control("native-start",self.settings.ui_text("系统开始菜单"),false,cx.listener(|this,_,_,cx|{
                    this.root_context=false;this.close_popups_from(0,cx);if let Some(h)=&this.hook{h.dismiss();}
                    if !hooks::native_start(){this.error=Some("系统开始菜单未能唤起".into());cx.notify();}
                }))))
                .when(self.settings.boolean("EnableSettings",true),|row|row.child(control("root-settings",self.settings.ui_text("设置"),false,cx.listener(|this,_,_,cx|this.navigate(Page::Settings,cx)))))
                .when(self.settings.boolean("EnableExit",true),|row|row.child(control("exit",self.settings.ui_text("退出"),false,cx.listener(|this,_,_,cx|{this.close_popups_from(0,cx);this.hook.take();cx.quit();})))));
        }
        shell

    }
}
pub fn run(replace:bool,initial_action:Option<InstanceAction>){
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move|cx|{
        gpui_kit::init(cx);
        let options=WindowOptions{window_bounds:Some(WindowBounds::centered(None,size(px(435.),px(520.)),cx)),
            window_background:WindowBackgroundAppearance::Blurred,kind:WindowKind::PopUp,titlebar:None,is_movable:false,..Default::default()};
        gpui_kit::open_window(options,cx,move|window,cx|cx.new(|cx|Menu::new(window,cx,replace,initial_action))).detach_and_log_err(cx);
    });
}
