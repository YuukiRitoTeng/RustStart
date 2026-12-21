//! Independent GPUI popup windows for the source menu's cascading containers.
//! The root Menu owns the entire chain and remains visible while a child is open.
use super::*;
use ruststart::openshell::cascade::{self,Area};
use std::sync::Mutex;
use windows::Win32::{Graphics::Gdi::{GetMonitorInfoW,MonitorFromWindow,MONITORINFO,MONITOR_DEFAULTTONEAREST},Foundation::RECT,UI::WindowsAndMessaging::GetWindowRect};

#[derive(Clone,Copy)]
pub(super) struct Anchor {
    parent:AnyWindowHandle, area:Area, work:Area, y:f32, display:Option<DisplayId>,
}
fn area(b:Bounds<Pixels>)->Area{
    Area{x:b.origin.x.into(),y:b.origin.y.into(),width:b.size.width.into(),height:b.size.height.into()}
}
fn hwnd(window:&Window)->Option<HWND>{
    match HasWindowHandle::window_handle(window).ok()?.as_raw(){
        RawWindowHandle::Win32(h)=>Some(HWND(h.hwnd.get() as *mut _)),_=>None,
    }
}
impl Anchor{
    fn capture(window:&Window,cx:&App)->Self{
        let display=window.display(cx);
        let parent=area(window.bounds());
        let mut work=display.as_ref().map(|d|area(d.visible_bounds())).unwrap_or(parent);
        // Convert the real monitor work area from physical coordinates relative
        // to this window, rather than guessing a taskbar height or position.
        if let Some(hwnd)=hwnd(window){
            let mut r=RECT::default();
            let mut info=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>()as u32,..Default::default()};
            if unsafe{GetWindowRect(hwnd,&mut r)}.is_ok()&&unsafe{GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&mut info)}.as_bool(){
                let scale=window.scale_factor().max(0.1);let w=info.rcWork;
                work=Area{x:parent.x+(w.left-r.left)as f32/scale,y:parent.y+(w.top-r.top)as f32/scale,
                    width:(w.right-w.left)as f32/scale,height:(w.bottom-w.top)as f32/scale};
            }
        }
        let mouse:f32=window.mouse_position().y.into();
        let y=if mouse>=0.&&mouse<parent.height{parent.y+mouse}else{parent.y};
        Self{parent:Window::window_handle(window),area:parent,work,y,display:display.map(|d|d.id())}
    }
}
struct Spec {
    title:String,
    select_last:bool,
    auto_columns:usize,
    animation:Option<(Instant,menu_behavior::Animation)>,
    rows:Vec<RowAction>,
    folder:Option<(Vec<String>,Vec<MenuItem>,bool)>,
    policy:cascade::Policy,
}
impl Spec{
    fn nodes(title:String,nodes:Vec<Node>)->Self{Self{title,select_last:false,auto_columns:1,animation:None,rows:nodes.into_iter().map(|n|RowAction::Node(n,false)).collect(),folder:None,policy:Default::default()}}
    fn commands(title:String,items:Vec<MenuItem>)->Self{Self{title,select_last:false,auto_columns:1,animation:None,rows:command_rows(items),folder:None,policy:Default::default()}}
    fn folder(title:String,roots:Vec<String>,items:Vec<MenuItem>,first:bool)->Self{Self{title,select_last:false,auto_columns:1,animation:None,rows:Vec::new(),folder:Some((roots,items,first)),policy:Default::default()}}
}
fn command_rows(items:Vec<MenuItem>)->Vec<RowAction>{
    items.into_iter().flat_map(|item|{
        if item.has_flag("INLINE")&&!item.children.is_empty(){item.children}else{vec![item]}
    }).map(RowAction::Command).collect()
}
fn split_nodes(rows:&mut Vec<RowAction>,columns:usize){
    if columns<=1||!rows.iter().all(|r|matches!(r,RowAction::Node(..))){return;}
    let per=rows.len().div_ceil(columns).max(1);
    for index in (per..rows.len()).step_by(per).rev(){
        rows.insert(index,RowAction::Command(MenuItem{name:format!("column-{index}"),kind:ItemKind::ColumnBreak,command:None,standard:None,link:None,label:None,tip:None,icon:None,flags:Vec::new(),children:Vec::new()}));
    }
}
fn row_columns(rows:&[RowAction])->Vec<usize>{
    let mut column=0;
    rows.iter().map(|row|{
        if matches!(row,RowAction::Command(i) if i.kind==ItemKind::ColumnBreak){column+=1;}
        column
    }).collect()
}
#[derive(Clone)]
enum Event { NativeDrag(String), OpenFolder(Node), Jumps(Node), Activate(RowAction), Hover(RowAction), Context(Node,bool), Drop(PendingDrop), SaveOrder(String,Vec<u32>), Close }
pub(super) struct PopupRecord { pub(super) key:String, handle:AnyWindowHandle, parent:AnyWindowHandle, left:bool,policy:cascade::Policy }
type Registry=Arc<Mutex<Vec<usize>>>;
struct Registration { registry:Registry, hwnd:usize, accessibility:bool }
impl Registration{
    fn new(registry:Option<Registry>,window:&Window,accessibility:bool)->Option<Self>{
        let registry=registry?;let hwnd=hwnd(window)?.0 as usize;
        registry.lock().ok()?.push(hwnd);
        if accessibility{hooks::popup_event(HWND(hwnd as *mut _),true);}
        Some(Self{registry,hwnd,accessibility})
    }
}
impl Drop for Registration{
    fn drop(&mut self){if self.accessibility{hooks::popup_event(HWND(self.hwnd as *mut _),false);}if let Ok(mut windows)=self.registry.lock(){windows.retain(|h|*h!=self.hwnd);}}
}

struct Popup {
    root:WeakEntity<Menu>,root_window:AnyWindowHandle,level:usize,parent:AnyWindowHandle,
    settings:RuntimeSettings,theme:ruststart::openshell::skin::Theme,
    skin_image:crate::skin_port::BitmapCache,
    icon_queue:icons::IconQueue,
    title:String,animation:Option<(Instant,menu_behavior::Animation)>,hover_tip:Option<String>,rows:Vec<RowAction>,focus:FocusHandle,scroll:ScrollHandle,scroll_epoch:u64,
    anchors:HashMap<usize,(FocusHandle,ScrollAnchor)>,selected:Option<usize>,hover:Option<usize>,hover_epoch:u64,loading:bool,error:Option<String>,
    _registration:Option<Registration>,
}
fn visible_command(item:&MenuItem,settings:&RuntimeSettings)->bool{
    !item.is_command("search_box")&&item.command.as_deref().is_none_or(|cmd|shell_port::command_available(cmd,settings))
}
fn selectable(row:&RowAction,settings:&RuntimeSettings)->bool{
    match row{RowAction::Command(i)=>i.kind==ItemKind::Command&&visible_command(i,settings),_=>true}
}
fn expandable(row:&RowAction,settings:&RuntimeSettings)->bool{
    match row {
        RowAction::Node(n,_)=>n.folder(),
        RowAction::Command(i)=>{
            let action=commands::resolve(i);
            match action{
                MenuAction::Programs=>settings.style()!=MenuStyle::Win7||settings.integer("ProgramsStyle",1)==0,
                MenuAction::Apps|MenuAction::RecentPrograms|MenuAction::Submenu=>true,
                MenuAction::Power(PowerCommand::ShutdownDialog)=>!i.has_flag("NOEXPAND")&&!i.children.is_empty(),
                MenuAction::Folder(_)=>!i.has_flag("NOEXPAND"),
                MenuAction::Shell(target)=>i.is_command("control_panel")&&!i.has_flag("NOEXPAND")&&target.starts_with("::{"),
                _=>false,
            }
        }
        _=>false,
    }
}
fn row_tip(row:&RowAction)->(Option<String>,bool){
    match row{
        RowAction::Node(n,_)=>(Some(n.target().to_owned()),n.folder()),
        RowAction::Command(i)=>(i.tip.clone().filter(|s|!s.is_empty()&&!s.starts_with('$')),false),
        RowAction::Search(e)=>(Some(e.target.clone()),false),
        RowAction::Jump(_)=>(None,false),
    }
}
fn key(row:&RowAction)->String{
    match row{RowAction::Node(n,_)=>format!("node:{}",n.target().to_lowercase()),RowAction::Command(i)=>format!("command:{}",i.name),RowAction::Search(e)=>format!("search:{}",e.target),RowAction::Jump(e)=>format!("jump:{}",e.label)}
}
fn apply_policy(rows:&mut Vec<RowAction>,policy:cascade::Policy,settings:&RuntimeSettings,key:Option<&str>)->Option<(String,Vec<u32>)>{
    // Respect saved row ordering; descending sort reverses the automatic
    // portion while retaining explicitly stored relative order.
    if policy.sort_za&&rows.iter().all(|r|matches!(r,RowAction::Node(..))){
        let mut start=0;
        while start<rows.len(){
            let order=match &rows[start]{RowAction::Node(n,_)=>n.item.order,_=>0};
            let end=rows[start..].iter().position(|r|matches!(r,RowAction::Node(n,_) if n.item.order!=order)).map_or(rows.len(),|i|start+i);
            rows[start..end].reverse();start=end;
        }
    }
    let save=key.filter(|key|policy.sort_once&&settings.boolean("EnableDragDrop",true)&&!settings.order.contains_key(*key)).map(|key|(
        key.to_owned(),rows.iter().filter_map(|r|match r{RowAction::Node(n,_)=>Some(n.item.name_hash()),_=>None}).collect()));
    for row in rows{
        if let RowAction::Node(n,_)=row{
            if policy.no_extensions{n.item.primary.display_name=cascade::hide_extension(n.name()).to_owned();}
            if policy.single_expand{n.item.primary.is_folder=false;}
        }
    }
    save
}
impl Popup{
    fn new(root:WeakEntity<Menu>,root_window:AnyWindowHandle,level:usize,parent:AnyWindowHandle,mut spec:Spec,settings:RuntimeSettings,theme:ruststart::openshell::skin::Theme,registry:Option<Registry>,window:&mut Window,cx:&mut Context<Self>)->Self{
        let focus=cx.focus_handle();focus.focus(window,cx);
        let accessibility=settings.boolean("EnableAccessibility",true);
        if let Some(hwnd)=hwnd(window){hooks::own_menu_shadow(hwnd,settings.boolean("MenuShadow",true));}
        let loading=spec.folder.is_some();
        let selected=if spec.select_last{spec.rows.iter().rposition(|r|selectable(r,&settings))}else{None};
        let policy=spec.policy;
        if let Some((roots,items,first))=spec.folder{
            let order_key=roots.first().cloned().unwrap_or_default();
            let settings=settings.clone();
            let task_settings=settings.clone();
            let task=cx.background_spawn(async move{shell_port::children(roots,task_settings)});
            cx.spawn_in(window,async move|this,cx|{
                let result=task.await;let _=this.update_in(cx,|this,window,cx|{
                    let mut commands=command_rows(items);
                    match result{
                        Ok(nodes)=>{
                            let mut rows=nodes.into_iter().map(|n|RowAction::Node(n,false)).collect::<Vec<_>>();
                            if let Some((key,order))=apply_policy(&mut rows,policy,&settings,Some(&order_key)){
                                this.emit(Event::SaveOrder(key,order),window,cx);
                            }
                            if first{commands.append(&mut rows);this.rows=commands;}else{rows.append(&mut commands);this.rows=rows;}
                        }
                        Err(e)=>{this.error=Some(e);this.rows=commands;}
                    }
                    this.loading=false;cx.notify();
                });
            }).detach();
        }else{apply_policy(&mut spec.rows,policy,&settings,None);split_nodes(&mut spec.rows,spec.auto_columns);}
        Self{root,root_window,level,parent,settings,theme,skin_image:Default::default(),icon_queue:Default::default(),title:spec.title,animation:spec.animation,hover_tip:None,rows:spec.rows,focus,scroll:ScrollHandle::new(),scroll_epoch:0,
            anchors:HashMap::new(),selected,hover:None,hover_epoch:0,loading,error:None,_registration:Registration::new(registry,window,accessibility)}
    }
    fn emit(&self,event:Event,window:&Window,cx:&mut Context<Self>){
        let anchor=Anchor::capture(window,cx);
        let root=self.root.clone();let root_window=self.root_window;let level=self.level;let parent=self.parent;
        // Release the current popup's GPUI borrow before changing the window
        // chain (closing the popup may remove this very view).
        cx.defer(move|cx|{
            let _=root_window.update(cx,|_,window,cx|{
                let _=root.update(cx,|menu,cx|menu.popup_event(event,anchor,level,parent,window,cx));
            });
        });
    }
    fn scroll_hover(&mut self,down:bool,over:bool,cx:&mut Context<Self>){
        self.scroll_epoch=self.scroll_epoch.wrapping_add(1);let epoch=self.scroll_epoch;
        if !over{return;}
        let speed=self.settings.integer("SubMenuScrollSpeed",3);
        let executor=cx.background_executor().clone();
        cx.spawn(async move|this,cx|{
            loop{
                let keep=this.update(cx,|this,cx|{if this.scroll_epoch!=epoch{return false;}let moved=scroll_step(&this.scroll,down,speed);if moved{cx.notify();}moved}).unwrap_or(false);
                if !keep{return;}
                executor.timer(Duration::from_millis(40)).await;
            }
        }).detach();
    }
    fn drag_hover_row(&mut self,index:usize,over:bool,window:&mut Window,cx:&mut Context<Self>){
        if (over&&self.hover!=Some(index))||(!over&&self.hover==Some(index)){
            self.hover_row(index,over,window,cx);
        }
    }
    fn hover_row(&mut self,index:usize,over:bool,window:&mut Window,cx:&mut Context<Self>){
        if !over{if self.hover==Some(index){self.hover=None;self.hover_tip=None;self.hover_epoch=self.hover_epoch.wrapping_add(1);cx.notify();}return;}
        if self.settings.boolean("EnableTouch",true)&&window.last_input_was_touch(){return;}
        self.selected=Some(index);self.hover=Some(index);self.hover_epoch=self.hover_epoch.wrapping_add(1);
        let epoch=self.hover_epoch;self.hover_tip=None;
        if let Some(action)=self.rows.get(index){
            let (tip,folder)=row_tip(action);
            if let (Some(tip),Some((show,hide)))=(tip,menu_behavior::infotip_delay(&self.settings,folder)){
                let executor=cx.background_executor().clone();
                cx.spawn_in(window,async move|this,cx|{
                    executor.timer(Duration::from_millis(show)).await;
                    let _=this.update_in(cx,|this,_,cx|{if this.hover_epoch==epoch{this.hover_tip=Some(tip);cx.notify();}});
                    executor.timer(Duration::from_millis(hide)).await;
                    let _=this.update_in(cx,|this,_,cx|{if this.hover_epoch==epoch{this.hover_tip=None;cx.notify();}});
                }).detach();
            }
        }
        let delay=menu_behavior::hover_delay(&self.settings,hooks::system_menu_delay(),false,self.rows.get(index).is_some_and(|r|matches!(r,RowAction::Command(i) if i.has_flag("SPLIT"))));
        let timer=cx.background_executor().timer(Duration::from_millis(delay));
        cx.spawn_in(window,async move|this,cx|{
            timer.await;
            let _=this.update_in(cx,|this,window,cx|{
                if this.hover_epoch==epoch&&this.hover==Some(index){
                    if let Some(row)=this.rows.get(index).cloned(){this.emit(Event::Hover(row),window,cx);}
                }
            });
        }).detach();cx.notify();
    }
    fn keyboard(&mut self,event:&KeyDownEvent,window:&mut Window,cx:&mut Context<Self>){
        let physical_key=event.keystroke.key.as_str();
        let k=if self.settings.rtl(){match physical_key{"left"=>"right","right"=>"left",_=>physical_key}}else{physical_key};let modifiers=event.keystroke.modifiers;
        if modifiers.control||modifiers.platform{return;}
        let rows=self.rows.iter().enumerate().filter(|(_,r)|selectable(r,&self.settings)).map(|(i,_)|i).collect::<Vec<_>>();
        let current=self.selected.and_then(|i|rows.iter().position(|r|*r==i));
        if self.settings.boolean("EnableAccelerators",true)&&(!self.settings.boolean("AltAccelerators",false)||modifiers.alt){
            let mut chars=k.chars();
            if let Some(c)=chars.next().filter(|c|c.is_alphabetic()&&chars.next().is_none()){
                let labels=rows.iter().map(|&i|self.rows[i].label(&self.settings)).collect::<Vec<_>>();
                let labels=labels.iter().map(|s|Some(s.as_str())).collect::<Vec<_>>();
                if let Some(action)=navigation::select_mnemonic(&labels,current,c){
                    use navigation::MnemonicAction::*;
                    let i=rows[match action{Select(i)|Activate(i)=>i}];
                    self.selected=Some(i);
                    if let Some((focus,anchor))=self.anchors.get(&i){focus.focus(window,cx);anchor.scroll_to(window,cx);}
                    if matches!(action,Activate(_)){
                        if let RowAction::Node(n,_) = &self.rows[i]{
                            if !n.folder(){
                                match menu_behavior::mnemonic(&self.settings,n.appid.is_some()){
                                    menu_behavior::Mnemonic::Select=>{},
                                    menu_behavior::Mnemonic::Run=>self.emit(Event::Activate(self.rows[i].clone()),window,cx),
                                    menu_behavior::Mnemonic::OpenJumps=>self.emit(Event::Jumps(n.clone()),window,cx),
                                }
                            }else{self.emit(Event::Activate(self.rows[i].clone()),window,cx);}
                        }else{self.emit(Event::Activate(self.rows[i].clone()),window,cx);}
                    }
                    cx.stop_propagation();cx.notify();return;
                }
            }
        }
        if modifiers.alt{return;}
        let all_columns=row_columns(&self.rows);
        let columns=rows.iter().map(|&i|all_columns[i]).collect::<Vec<_>>();
        let direction=match k{"up"=>Some(Direction::Up),"down"=>Some(Direction::Down),"home"=>Some(Direction::First),"end"=>Some(Direction::Last),"left"=>Some(Direction::Left),"right"=>Some(Direction::Right),_=>None};
        let next=direction.and_then(|d|navigation::select(&columns,current,d));
        if let Some(i)=next.filter(|_|k!="right"||!self.selected.and_then(|i|self.rows.get(i)).is_some_and(|r|expandable(r,&self.settings))){
            self.selected=Some(rows[i]);if let Some((focus,anchor))=self.anchors.get(&rows[i]){focus.focus(window,cx);anchor.scroll_to(window,cx);}
        }else{match k{
            "escape"|"left"=>self.emit(Event::Close,window,cx),
            "enter"|"space"|"right"=>if let Some(row)=self.selected.and_then(|i|self.rows.get(i)).cloned(){
                if k!="right"||expandable(&row,&self.settings){self.emit(Event::Activate(row),window,cx);}
            },
            "menu"|"f10" if k=="menu"||modifiers.shift=>if let Some(RowAction::Node(node,pinned))=self.selected.and_then(|i|self.rows.get(i)){
                if self.settings.boolean("EnableContextMenu",true)&&!node.item.is_apps_folder{self.emit(Event::Context(node.clone(),*pinned),window,cx);}
            },
            _=>return,
        }}
        cx.stop_propagation();cx.notify();
    }
}
impl Render for Popup{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let mut rows=div().id("cascade-items").track_scroll(&self.scroll).flex_1().min_h(px(0.)).overflow_y_scroll().overflow_x_scroll().flex().when(self.settings.rtl(),|d|d.flex_row_reverse()).gap_2()
            .on_scroll(cx.listener(|this,_,_,cx|{this.hover_epoch=this.hover_epoch.wrapping_add(1);this.hover=None;this.hover_tip=None;cx.notify();}));
        let columns=row_columns(&self.rows);
        let widths=(0..=columns.last().copied().unwrap_or(0)).map(|i|{
            self.rows.iter().zip(&columns).filter(|(_,c)|**c==i).map(|(r,_)|r.label(&self.settings).chars().count()).max().unwrap_or(8)
        }).collect::<Vec<_>>();
        let make_column=|index:usize|{
            let d=div().flex().flex_col().min_w(px(120.)).gap_1();
            if self.settings.boolean("SameSizeColumns",true){d.flex_1()}else{d.flex_none().w(px((widths.get(index).copied().unwrap_or(8) as f32*8.+58.).clamp(120.,menu_behavior::submenu_width(&self.settings,self.theme.font_size.unwrap_or(14.)))))}
        };
        let mut current_col=0usize;
        let mut column=make_column(current_col);
        if self.loading{column=column.child(div().p_3().child(self.settings.ui_text("正在加载…")));}
        let selection=self.theme.submenu_selection;let selection_text=self.theme.submenu_selection_text;
        for (index,action) in self.rows.iter().enumerate(){
            if let RowAction::Command(item)=action{
                if item.kind==ItemKind::ColumnBreak{rows=rows.child(column);current_col+=1;column=make_column(current_col);continue;}
                if item.kind==ItemKind::ColumnPadding{column=column.child(div().flex_1().min_h(px(4.)));continue;}
                if item.kind==ItemKind::Separator{column=column.child(div().h(px(1.)).my_1().bg(rgba(0xadc8cb55)));continue;}
                if item.kind!=ItemKind::Command||!visible_command(item,&self.settings){continue;}
            }
            let label=match action{RowAction::Node(n,_)=>n.name().to_owned(),RowAction::Command(i)=>match commands::resolve(i){
                MenuAction::Power(p @ (PowerCommand::Shutdown|PowerCommand::Restart)) if shell_port::updates_available(&self.settings)=>power_action_label(&self.settings,p),
                _=>navigation::display_label(&self.settings.item_label(i)),
            },RowAction::Search(e)=>e.name.clone(),RowAction::Jump(e)=>e.label.clone()};
            let action=action.clone();let over=expandable(&action,&self.settings);
            let (focus,anchor)=self.anchors.entry(index).or_insert_with(||(cx.focus_handle().tab_stop(true),ScrollAnchor::for_handle(self.scroll.clone()))).clone();
            let mut row=div().id(SharedString::from(format!("popup-row-{index}"))).anchor_scroll(Some(anchor)).track_focus(&focus).role(Role::MenuItem).aria_label(label.clone()).aria_selected(self.selected==Some(index)).flex().when(self.settings.rtl(),|d|d.flex_row_reverse().text_right()).items_center().gap_2().w_full().min_h(px(if self.theme.touch{44.}else{30.})).px_2().py_1().rounded_md().cursor_pointer()
                .when(self.selected==Some(index),|d|d.bg(rgb(selection)).text_color(rgb(selection_text))).hover(move|d|d.bg(rgb(selection)).text_color(rgb(selection_text)))
                .on_hover(cx.listener(move|this,hover:&bool,window,cx|this.hover_row(index,*hover,window,cx)))
                .on_click(cx.listener({let action=action.clone();move|this,_,window,cx|{this.hover_epoch=this.hover_epoch.wrapping_add(1);this.selected=Some(index);if let RowAction::Node(n,_) = &action{
                    if n.folder()&&!n.item.is_apps_folder&&this.settings.boolean("SingleClickFolders",false){
                        this.emit(Event::OpenFolder(n.clone()),window,cx);return;
                    }
                }
                this.emit(Event::Activate(action.clone()),window,cx);}}));
            if let RowAction::Node(n,pinned)=&action{
                row=row.child(icon(n,24.,&self.icon_queue));
                if n.item.is_new&&self.settings.boolean("HighlightNew",true){row=row.bg(rgba(0x60824e66));}
                if self.settings.boolean("EnableContextMenu",true)&&!n.item.is_apps_folder{
                    let n=n.clone();let pinned=*pinned;
                    row=row.on_mouse_down(MouseButton::Right,cx.listener(move|this,_,window,cx|this.emit(Event::Context(n.clone(),pinned),window,cx)));
                }
                if self.settings.boolean("EnableDragDrop",true)&&!n.item.is_apps_folder{
                    let drag=DragItem{node:n.clone(),pinned:*pinned};
                    row=row.on_drag(drag,|value,_,_,cx|cx.new(|_|DragLabel(value.node.name().into())))
                        .on_drag_move::<DragItem>(cx.listener(move|this,event:&DragMoveEvent<DragItem>,window,cx|{
                            if hooks::left_button_down()&&hooks::cursor_outside_owned_menu(){
                                if let Some(drag)=event.dragged_item().downcast_ref::<DragItem>(){
                                    let target=drag.node.target().to_owned();
                                    if cx.stop_active_drag(window){this.emit(Event::NativeDrag(target),window,cx);}
                                }
                            }
                        }));
                    if n.folder(){
                        row=row.on_drag_move::<DragItem>(cx.listener(move|this,event:&DragMoveEvent<DragItem>,window,cx|{
                            this.drag_hover_row(index,event.bounds.contains(&event.event.position),window,cx);
                        })).on_drag_move::<ExternalPaths>(cx.listener(move|this,event:&DragMoveEvent<ExternalPaths>,window,cx|{
                            this.drag_hover_row(index,event.bounds.contains(&event.event.position),window,cx);
                        }));
                    }
                    if n.folder()&&std::path::Path::new(n.target()).is_dir(){
                        let destination=std::path::PathBuf::from(n.target());let internal=destination.clone();
                        row=row.on_drop(cx.listener(move|this,drag:&ExternalPaths,window,cx|{
                            this.emit(Event::Drop(PendingDrop{paths:drag.paths().to_vec(),destination:destination.clone()}),window,cx);
                        })).on_drop(cx.listener(move|this,drag:&DragItem,window,cx|{
                            let path=std::path::PathBuf::from(drag.node.target());
                            if path.is_absolute()&&path.exists(){this.emit(Event::Drop(PendingDrop{paths:vec![path],destination:internal.clone()}),window,cx);}
                        }));
                    }
                }
            }
            if let RowAction::Command(item)=&action{
                if let Some(path)=self.icon_queue.command(item){row=row.child(img(path).size(px(24.)));}
            }
            row=row.child(div().flex_1().text_sm().overflow_hidden().child(label));
            if let RowAction::Node(node,_)=&action{
                if !node.folder()&&self.settings.boolean("EnableJumplists",true)&&node.appid.is_some(){
                    let node=node.clone();
                    row=row.child(div().id(SharedString::from(format!("popup-jump-arrow-{index}"))).role(Role::Button).aria_label(self.settings.ui_text("跳转列表")).px_2().child("›").on_click(cx.listener(move|this,_,window,cx|{cx.stop_propagation();this.emit(Event::Jumps(node.clone()),window,cx);})));
                }
            }
            if over{
                let arrow=action.clone();
                row=row.child(div().id(SharedString::from(format!("popup-arrow-{index}"))).px_2().child(if self.settings.rtl(){"‹"}else{"›"}).on_click(cx.listener(move|this,_,window,cx|{cx.stop_propagation();this.emit(Event::Activate(arrow.clone()),window,cx);})));
            }
            column=column.child(row);
        }
        if !self.loading&&self.rows.is_empty(){column=column.child(div().p_3().child(self.settings.ui_text("没有项目")));}
        if let Some(error)=&self.error{column=column.child(div().p_2().text_sm().child(error.clone()));}
        rows=rows.child(column);
        let requests=self.rows.iter().filter_map(|row|icons::IconQueue::for_row(&self.settings,row)).collect::<Vec<_>>();
        if let Some((generation,batch))=self.icon_queue.start(requests){
            let task=cx.background_spawn(async move{icons::resolve(batch)});
            cx.spawn(async move|this,cx|{
                let result=task.await;let _=this.update(cx,|this,cx|{if this.icon_queue.complete(generation,result){cx.notify();}});
            }).detach();
        }
        let opacity=menu_behavior::opacity(&self.settings);
        let background=self.skin_image.get(self.theme.submenu_bitmap.as_ref(),window,None);
        let (alpha,dy)=if let Some((start,a))=self.animation{
            let elapsed=start.elapsed().as_millis() as u64;
            if elapsed<a.millis{window.request_animation_frame();a.visual(elapsed)}else{self.animation=None;(1.,0.)}
        }else{(1.,0.)};
        let mut popup=div().relative().top(px(dy)).opacity(alpha).overflow_hidden().id("cascade-popup").role(Role::Menu).aria_label(self.title.clone()).track_focus(&self.focus).size_full().pl(px(self.theme.submenu_padding[0]as f32)).pt(px(self.theme.submenu_padding[1]as f32)).pr(px(self.theme.submenu_padding[2]as f32)).pb(px(self.theme.submenu_padding[3]as f32)).rounded_lg().bg(rgba(if background.is_some(){0}else{(menu_behavior::glass_color(&self.settings,self.theme.submenu)<<8)|opacity})).text_color(rgb(self.theme.submenu_text))
            .flex().flex_col().gap_1();
        if let Some(image)=background{popup=popup.child(img(ImageSource::Render(image)).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill));}
        if let Some(tip)=&self.hover_tip{popup=popup.child(div().absolute().bottom(px(8.)).left(px(8.)).right(px(8.)).p_2().rounded_md().bg(rgba(0x16252ef8)).text_color(rgb(0xeaf4f5)).text_xs().child(tip.clone()));}
        let scrolling=self.scroll.max_offset().y>px(0.);
        if scrolling{popup=popup.child(div().id("popup-scroll-up").w_full().text_center().cursor_pointer().child("⌃").on_hover(cx.listener(|this,over:&bool,_,cx|this.scroll_hover(false,*over,cx))).on_click(cx.listener(|this,_,_,cx|{scroll_step(&this.scroll,false,this.settings.integer("SubMenuScrollSpeed",3));cx.notify();})));}
        popup.child(div().text_sm().px_2().py_1().child(self.title.clone()))
            .when_some(self.theme.submenu_font.clone().or_else(||self.theme.font.clone()),|d,font|d.font_family(font))
            .when_some(self.theme.submenu_font_size.or(self.theme.font_size),|d,n|d.text_size(px(n)))
            .capture_key_down(cx.listener(|this,event:&KeyDownEvent,window,cx|this.keyboard(event,window,cx))).child(rows)
            .when(scrolling,|d|d.child(div().id("popup-scroll-down").w_full().text_center().cursor_pointer().child("⌄").on_hover(cx.listener(|this,over:&bool,_,cx|this.scroll_hover(true,*over,cx))).on_click(cx.listener(|this,_,_,cx|{scroll_step(&this.scroll,true,this.settings.integer("SubMenuScrollSpeed",3));cx.notify();}))))
    }
}

impl Menu {
    fn popup_spec(&self,action:&RowAction,parent_policy:cascade::Policy)->Result<Option<Spec>,String>{
        if !expandable(action,&self.settings){return Ok(None);}
        let mut spec=match action{
            RowAction::Node(node,_)=>Spec::folder(node.name().to_owned(),node.roots(),Vec::new(),false),
            RowAction::Command(item)=>{
                let label=self.settings.item_label(item);
                match commands::resolve(item){
                    MenuAction::Programs=>{
                        let mut nodes=self.catalog.programs.clone();
                        if self.settings.boolean("AllProgramsMetro",true){nodes.push(Node{item:ruststart::openshell::programs_tree::apps_folder("应用".into(),false),icon:None,appid:None,folder_target:None});}
                        Spec::nodes(label,nodes)
                    }
                    MenuAction::Apps=>Spec::nodes(label,self.catalog.apps.clone()),
                    MenuAction::RecentPrograms=>Spec::nodes(label,self.recent()),
                    MenuAction::Submenu|MenuAction::Power(PowerCommand::ShutdownDialog)=>Spec::commands(label,item.children.clone()),
                    MenuAction::Folder(names)=>Spec::folder(label,shell_port::known_targets(&names)?,item.children.clone(),item.has_flag("ITEMS_FIRST")),
                    MenuAction::Shell(target)=>Spec::folder(label,vec![target],item.children.clone(),item.has_flag("ITEMS_FIRST")),
                    _=>return Ok(None)
                }
            }
            _=>return Ok(None),
        };
        spec.policy=parent_policy.child(match action{RowAction::Command(item)=>Some(item),_=>None});
        Ok(Some(spec))
    }
    pub(super) fn close_popups_from(&mut self,depth:usize,cx:&mut Context<Self>){
        self.popup_epoch=self.popup_epoch.wrapping_add(1);
        if depth==0{self.root_hover=None;self.hover_tip=None;self.root_hover_epoch=self.root_hover_epoch.wrapping_add(1);}
        if depth>=self.popups.len(){return;}
        for entry in self.popups.drain(depth..).rev(){let _=entry.handle.update(cx,|_,window,_|window.remove_window());}
    }
    fn start_popup(&mut self,depth:usize,action:&RowAction,mut spec:Spec,anchor:Anchor,root_window:AnyWindowHandle,hover:bool,cx:&mut Context<Self>){
        if depth>=16||depth>self.popups.len(){return;}
        let key=key(action);
        if let Some(existing)=self.popups.get(depth).filter(|p|p.key==key&&p.parent==anchor.parent){
            if !hover{let _=existing.handle.update(cx,|_,window,_|window.activate_window());}
            return;
        }
        let replaced=self.popups.get(depth).is_some();
        self.close_popups_from(depth,cx);let epoch=self.popup_epoch;
        if !replaced||self.settings.boolean("SubMenuAnimationAlways",false){spec.animation=hooks::menu_animation(&self.settings,true).map(|a|(Instant::now(),a));}
        let column_width=menu_behavior::submenu_width(&self.settings,self.theme.font_size.unwrap_or(14.));
        if spec.folder.is_none()&&spec.rows.iter().all(|r|matches!(r,RowAction::Node(..))){
            let max_rows=((anchor.work.height.min(580.)-44.)/34.).floor().max(1.) as usize;
            let columns=menu_behavior::program_columns(spec.rows.len(),max_rows,column_width,anchor.work.width,self.settings.integer("ScrollType",1));
            spec.auto_columns=columns;
        }
        let columns=(row_columns(&spec.rows).last().copied().unwrap_or(0)+1).max(spec.auto_columns);
        let height=if spec.folder.is_some(){480.}else{((spec.rows.len().div_ceil(columns))as f32*34.+44.).clamp(116.,580.)};
        spec.select_last=!hover&&self.settings.boolean("SelectLastShutdown",false)&&matches!(action,RowAction::Command(i) if i.is_command("shutdown_box"));
        let policy=spec.policy;
        let y=if policy.open_up{anchor.y-height.min(anchor.work.height)+32.}else{anchor.y};
        let (bounds,left)=cascade::place(anchor.area,anchor.work,y,column_width*columns as f32,height,depth.checked_sub(1).and_then(|i|self.popups.get(i)).map_or(self.settings.rtl(),|p|p.left));
        let settings=self.settings.clone();
        let mut theme=self.theme.clone();
        if matches!(action,RowAction::Command(item) if item.is_command("programs")||item.is_command("apps")){
            match crate::skin_port::programs_skin(&settings,self.skin_dpi){
                Ok(Some(value))=>theme=value,
                Err(e) if settings.boolean("ReportSkinErrors",false)=>self.error=Some(format!("程序菜单皮肤读取失败：{e}")),
                _=>{},
            }
        }
        let registry=self.hook.as_ref().map(HookSession::popup_registry);
        let root=cx.weak_entity();
        let options=WindowOptions{window_bounds:Some(WindowBounds::Windowed(Bounds{origin:point(px(bounds.x),px(bounds.y)),size:size(px(bounds.width),px(bounds.height))})),display_id:anchor.display,
            window_background:if settings.boolean("EnableGlass",true){WindowBackgroundAppearance::Blurred}else{WindowBackgroundAppearance::Opaque},
            kind:WindowKind::PopUp,titlebar:None,is_movable:false,is_resizable:false,focus:!hover,..Default::default()};
        let task=cx.open_window(options,move|window,cx|cx.new(|cx|Popup::new(root,root_window,depth,anchor.parent,spec,settings,theme,registry,window,cx)));
        crate::menu_sound::play(&self.settings,"SoundPopup");
        cx.spawn(async move|this,cx|{
            let result=task.await;
            let _=this.update(cx,|this,cx|{
                match result{
                    Ok(handle)=>{
                        let handle:AnyWindowHandle=handle.into();
                        if this.popup_epoch==epoch&&this.popups.len()==depth{
                            this.popups.push(PopupRecord{key,handle,parent:anchor.parent,left,policy});
                        }else{let _=handle.update(cx,|_,window,_|window.remove_window());}
                    }
                    Err(e)=>this.error=Some(format!("无法打开级联菜单：{e}")),
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn open_programs(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if let Some(row)=ruststart::openshell::catalog::standard("programs"){
            let item=MenuItem{name:"programs".into(),kind:ItemKind::Command,command:Some(row.command.clone()),standard:Some(row),link:None,label:None,tip:None,icon:None,flags:Vec::new(),children:Vec::new()};
            self.activate_root_row(RowAction::Command(item),window,cx);
        }
    }
    pub(super) fn activate_root_row(&mut self,action:RowAction,window:&mut Window,cx:&mut Context<Self>){
        self.root_hover_epoch=self.root_hover_epoch.wrapping_add(1);
        self.activate_from(action,Anchor::capture(window,cx),0,window,false,cx);
    }
    pub(super) fn drag_hover_root(&mut self,action:RowAction,over:bool,window:&mut Window,cx:&mut Context<Self>){
        let matches=self.root_hover.as_ref()==Some(&key(&action));
        if (over&&!matches)||(!over&&matches){self.hover_root_row(action,over,window,cx);}
    }
    pub(super) fn hover_root_row(&mut self,action:RowAction,over:bool,window:&mut Window,cx:&mut Context<Self>){
        if self.context.is_some()||self.confirmation.is_some()||self.pending_drop.is_some()||self.jump_context.is_some(){return;}
        let key=key(&action);
        if !over{
            if self.root_hover.as_ref()==Some(&key){self.root_hover=None;self.hover_tip=None;cx.notify();self.root_hover_epoch=self.root_hover_epoch.wrapping_add(1);}
            return;
        }
        if self.settings.boolean("EnableTouch",true)&&window.last_input_was_touch(){return;}
        self.root_hover=Some(key);self.root_hover_epoch=self.root_hover_epoch.wrapping_add(1);let epoch=self.root_hover_epoch;self.hover_tip=None;cx.notify();
        let (tip,folder)=row_tip(&action);
        if let (Some(tip),Some((show,hide)))=(tip,menu_behavior::infotip_delay(&self.settings,folder)){
            let executor=cx.background_executor().clone();
            cx.spawn_in(window,async move|this,cx|{
                executor.timer(Duration::from_millis(show)).await;
                let _=this.update_in(cx,|this,_,cx|{if this.root_hover_epoch==epoch{this.hover_tip=Some(tip);cx.notify();}});
                executor.timer(Duration::from_millis(hide)).await;
                let _=this.update_in(cx,|this,_,cx|{if this.root_hover_epoch==epoch{this.hover_tip=None;cx.notify();}});
            }).detach();
        }
        let inline_programs=matches!(&action,RowAction::Command(i) if i.is_command("programs"))&&self.settings.style()==MenuStyle::Win7&&self.settings.integer("ProgramsStyle",1)==1;
        if self.popups.is_empty()&&!expandable(&action,&self.settings)&&!inline_programs{return;}
        let delay=menu_behavior::hover_delay(&self.settings,hooks::system_menu_delay(),inline_programs,matches!(&action,RowAction::Command(i) if i.has_flag("SPLIT")));
        let timer=cx.background_executor().timer(Duration::from_millis(delay));
        cx.spawn_in(window,async move|this,cx|{
            timer.await;
            let _=this.update_in(cx,|this,window,cx|{
                if this.root_hover_epoch==epoch{if inline_programs{this.close_popups_from(0,cx);this.navigate(Page::Programs,cx);}else{this.activate_from(action,Anchor::capture(window,cx),0,window,true,cx);}}
            });
        }).detach();
    }
    fn activate_from(&mut self,action:RowAction,anchor:Anchor,depth:usize,window:&mut Window,hover:bool,cx:&mut Context<Self>){
        let parent_policy=depth.checked_sub(1).and_then(|i|self.popups.get(i)).map(|p|p.policy).unwrap_or_default();
        let track=depth==0||parent_policy.track_recent;
        match self.popup_spec(&action,parent_policy){
            Ok(Some(spec))=>{self.start_popup(depth,&action,spec,anchor,Window::window_handle(window),hover,cx);return;}
            Err(e)=>{self.error=Some(e);cx.notify();return;}
            Ok(None)=>{}
        }
        self.close_popups_from(if hover{depth}else{0},cx);
        if hover{return;}
        if depth>0{window.activate_window();}
        match action{
            RowAction::Node(node,_)=>if node.folder(){self.node_click(&node,cx)}else{self.launch_with_tracking(node.target(),None,false,track,cx)},
            RowAction::Command(item)=>self.command(item,window,track,cx),
            RowAction::Search(entry)=>self.launch(&entry.target,None,false,cx),
            RowAction::Jump(row)=>self.open_jump(row,cx),
        }
    }
    fn popup_event(&mut self,event:Event,anchor:Anchor,level:usize,parent:AnyWindowHandle,window:&mut Window,cx:&mut Context<Self>){
        // First-open order is safe even if enumeration finished before the
        // window registration or the user already closed that submenu.
        let event=match event{
            Event::SaveOrder(key,order)=>{if !self.settings.order.contains_key(&key)&&!order.is_empty(){self.settings.order.insert(key,order);self.persist();}return;}
            other=>other,
        };
        // An event queued by an already-replaced sibling must not open a new branch.
        if !self.popups.get(level).is_some_and(|p|p.handle==anchor.parent){return;}
        match event{
            Event::NativeDrag(target)=>self.native_drag_out(target,cx),
            Event::OpenFolder(node)=>{self.close_popups_from(0,cx);window.activate_window();self.open_folder_target(&node,cx);}
            Event::Jumps(node)=>{self.close_popups_from(0,cx);window.activate_window();self.show_jumps(node,cx);}
            Event::Activate(action)=>self.activate_from(action,anchor,level+1,window,false,cx),
            Event::Hover(action)=>self.activate_from(action,anchor,level+1,window,true,cx),
            Event::Context(node,pinned)=>{self.close_popups_from(0,cx);self.context=Some((node,pinned));self.context_expanded=None;window.activate_window();cx.notify();}
            Event::Drop(drop)=>{self.close_popups_from(0,cx);self.pending_drop=Some(drop);window.activate_window();cx.notify();}
            Event::SaveOrder(..)=>unreachable!(),
            Event::Close=>{
                self.close_popups_from(level,cx);
                if parent==Window::window_handle(window){window.activate_window();}
                else{let _=parent.update(cx,|_,w,_|w.activate_window());}
            }
        }
    }
}
