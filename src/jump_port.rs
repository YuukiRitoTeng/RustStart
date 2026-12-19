//! Open-Shell JumpLists.cpp port. The undocumented Windows interfaces are
//! only called after a successful QueryInterface for the exact upstream IID.
//! Unsupported Windows builds fall back to documented document lists.
//! No COM interface crosses a thread boundary.
use crate::shell_port::{Apartment,display,text,wide,result};
use std::{collections::HashSet,ffi::c_void,path::Path,ptr};
use windows::{core::{GUID,HRESULT,IUnknown,IUnknown_Vtbl,Interface,PCWSTR,PWSTR},Win32::{
    Foundation::PROPERTYKEY,
    System::Com::{CoCreateInstance,CoTaskMemFree,CLSCTX_INPROC_SERVER,StructuredStorage::{PropVariantClear,PropVariantToBoolean,PropVariantToStringAlloc}},
    UI::Shell::{*,Common::{IObjectArray,IObjectCollection},PropertiesSystem::{IPropertyStore,PSGetPropertyKeyFromName}}
}};
type Raw=*mut c_void;
const AUTO_CLASS:GUID=GUID::from_u128(0xf0ae1542_f497_484b_a175_a20db09144ba);
const CUSTOM_CLASS:GUID=GUID::from_u128(0x77f10cf0_3db5_4966_b520_b7c54fd35ed6);
const AUTO_OLD:GUID=GUID::from_u128(0xbc10dce3_62f2_4bc6_af37_db46ed7873c4);
const AUTO_10:GUID=GUID::from_u128(0xe9c5ef8d_fd41_4f72_ba87_eb03bad5817c);
const CUSTOM_10A:GUID=GUID::from_u128(0xfebd543d_1f7b_4b38_940b_5933bd2cb21b);
const CUSTOM_10B:GUID=GUID::from_u128(0x507101cd_f6ad_46c8_8e20_eeb9e6bac47f);

#[repr(C)]
struct AutoOld {
    base:IUnknown_Vtbl,
    initialize:unsafe extern "system" fn(Raw,PCWSTR,PCWSTR,PCWSTR)->HRESULT,
    has_list:usize,
    get_list:unsafe extern "system" fn(Raw,i32,u32,*const GUID,*mut Raw)->HRESULT,
    add_usage:usize,
    pin:unsafe extern "system" fn(Raw,Raw,i32)->HRESULT,
    is_pinned:usize,
    remove:unsafe extern "system" fn(Raw,Raw)->HRESULT,
}
#[repr(C)]
struct Auto10 {
    base:IUnknown_Vtbl,
    initialize:unsafe extern "system" fn(Raw,PCWSTR,PCWSTR,PCWSTR)->HRESULT,
    has_list:usize,
    get_list:unsafe extern "system" fn(Raw,i32,u32,u32,*const GUID,*mut Raw)->HRESULT,
    add_usage:usize,
    pin:unsafe extern "system" fn(Raw,Raw,i32)->HRESULT,
    is_pinned:usize,
    remove:unsafe extern "system" fn(Raw,Raw)->HRESULT,
}
#[repr(C)]
struct Category{kind:i32,name_or_subtype:usize,count:i32,pad:[i32;10]}
#[repr(C)]
struct Custom {
    base:IUnknown_Vtbl,
    set_min_items:usize,
    set_appid:unsafe extern "system" fn(Raw,PCWSTR)->HRESULT,
    get_slot_count:usize,
    get_category_count:unsafe extern "system" fn(Raw,*mut u32)->HRESULT,
    get_category:unsafe extern "system" fn(Raw,u32,i32,*mut Category)->HRESULT,
    delete_category:usize,
    enumerate:unsafe extern "system" fn(Raw,u32,*const GUID,*mut Raw)->HRESULT,
    remove:unsafe extern "system" fn(Raw,Raw)->HRESULT,
}

fn query(obj:&IUnknown,iid:&GUID)->Option<IUnknown>{
    let mut raw:Raw=ptr::null_mut();
    let hr=unsafe{obj.query(iid,&mut raw)};
    if hr.is_ok()&&!raw.is_null(){Some(unsafe{IUnknown::from_raw(raw)})}else{None}
}
/// SAFETY: callers pass an object acquired using the exact private IID
/// described by V; the object lives longer than this borrowed vtable.
unsafe fn vtable<V>(obj:&IUnknown)->&V{unsafe{&**(obj.as_raw() as *const *const V)}}
fn collection(hr:HRESULT,raw:Raw)->Option<IObjectArray>{
    if hr.is_err()||raw.is_null(){return None;}
    let arr=unsafe{IObjectCollection::from_raw(raw)};
    arr.cast().ok()
}
enum Automatic{Old(IUnknown),Win10(IUnknown)}
impl Automatic{
    fn new(appid:&str)->Option<Self>{
        let obj:IUnknown=unsafe{CoCreateInstance(&AUTO_CLASS,None,CLSCTX_INPROC_SERVER)}.ok()?;
        let id=wide(appid);
        for (iid,old) in [(AUTO_OLD,true),(AUTO_10,false)]{
            if let Some(iface)=query(&obj,&iid){
                let p=iface.as_raw();
                let hr=unsafe{
                    if old{(vtable::<AutoOld>(&iface).initialize)(p,PCWSTR(id.as_ptr()),PCWSTR::null(),PCWSTR::null())}
                    else{(vtable::<Auto10>(&iface).initialize)(p,PCWSTR(id.as_ptr()),PCWSTR::null(),PCWSTR::null())}
                };
                if hr.is_ok(){return Some(if old{Self::Old(iface)}else{Self::Win10(iface)});}
            }
        }
        None
    }
    fn get(&self,kind:i32,max:u32)->Option<IObjectArray>{
        let mut raw:Raw=ptr::null_mut();
        let hr=unsafe{match self{
            Self::Old(o)=>(vtable::<AutoOld>(o).get_list)(o.as_raw(),kind,max,&IObjectCollection::IID,&mut raw),
            Self::Win10(o)=>(vtable::<Auto10>(o).get_list)(o.as_raw(),kind,max,1,&IObjectCollection::IID,&mut raw),
        }};
        collection(hr,raw)
    }
    fn edit(&self,item:&IUnknown,op:JumpEdit)->Result<(),String>{
        let pin=if op==JumpEdit::Pin{-1}else{-2};
        let hr=unsafe{match self{
            Self::Old(o)=>if op==JumpEdit::Remove{(vtable::<AutoOld>(o).remove)(o.as_raw(),item.as_raw())}else{(vtable::<AutoOld>(o).pin)(o.as_raw(),item.as_raw(),pin)},
            Self::Win10(o)=>if op==JumpEdit::Remove{(vtable::<Auto10>(o).remove)(o.as_raw(),item.as_raw())}else{(vtable::<Auto10>(o).pin)(o.as_raw(),item.as_raw(),pin)},
        }};
        result(hr.ok())
    }
}
fn custom(appid:&str)->Option<IUnknown>{
    let obj:IUnknown=unsafe{CoCreateInstance(&CUSTOM_CLASS,None,CLSCTX_INPROC_SERVER)}.ok()?;
    let id=wide(appid);
    for iid in [CUSTOM_10A,CUSTOM_10B]{
        if let Some(iface)=query(&obj,&iid){
            if unsafe{(vtable::<Custom>(&iface).set_appid)(iface.as_raw(),PCWSTR(id.as_ptr()))}.is_ok(){return Some(iface);}
        }
    }
    None
}
fn custom_get(obj:&IUnknown,index:u32)->Option<IObjectArray>{
    let mut raw=ptr::null_mut();
    let hr=unsafe{(vtable::<Custom>(obj).enumerate)(obj.as_raw(),index,&IObjectCollection::IID,&mut raw)};
    collection(hr,raw)
}
fn buffer_string(buffer:&[u16])->String{String::from_utf16_lossy(&buffer[..buffer.iter().position(|c|*c==0).unwrap_or(buffer.len())])}
fn indirect(s:&str)->String{
    if !s.starts_with('@'){return s.to_owned();}
    let mut buf=[0u16;1024];
    if unsafe{SHLoadIndirectString(PCWSTR(wide(s).as_ptr()),&mut buf,None)}.is_ok(){buffer_string(&buf)}else{s.to_owned()}
}
fn property_string(store:&IPropertyStore,name:&str)->Option<String>{
    let mut key=PROPERTYKEY::default();
    unsafe{PSGetPropertyKeyFromName(PCWSTR(wide(name).as_ptr()),&mut key)}.ok()?;
    let mut value=unsafe{store.GetValue(&key)}.ok()?;
    let s=unsafe{PropVariantToStringAlloc(&value)}.ok().and_then(text);
    let _=unsafe{PropVariantClear(&mut value)};s.filter(|s|!s.is_empty())
}
fn separator(store:&IPropertyStore)->bool{
    let mut key=PROPERTYKEY::default();
    if unsafe{PSGetPropertyKeyFromName(windows::core::w!("System.AppUserModel.IsDestListSeparator"),&mut key)}.is_err(){return false;}
    let Ok(mut value)=(unsafe{store.GetValue(&key)})else{return false;};
    let sep=unsafe{PropVariantToBoolean(&value)}.is_ok_and(|v|v.as_bool());
    let _=unsafe{PropVariantClear(&mut value)};sep
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum JumpKind{Pinned,Recent,Frequent,Custom,Tasks,Separator}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum JumpEdit{Pin,Unpin,Remove}
#[derive(Clone,Debug)]
pub struct JumpEntry {pub label:String,pub target:String,pub arguments:Option<String>,pub appid:String,pub kind:JumpKind,pub category:u32,pub private:bool}
impl JumpEntry{
    fn identity(&self)->(String,Option<String>){(self.target.to_lowercase(),self.arguments.clone())}
}
fn entry(item:&IUnknown,appid:&str,kind:JumpKind,category:u32,private:bool)->Option<JumpEntry>{
    let (label,target,arguments)=if let Ok(shell)=item.cast::<IShellItem>(){
        (display(&shell,SIGDN_NORMALDISPLAY)?,display(&shell,SIGDN_DESKTOPABSOLUTEPARSING)?,None)
    }else if let Ok(link)=item.cast::<IShellLinkW>(){
        let store=link.cast::<IPropertyStore>().ok();
        if kind==JumpKind::Tasks&&store.as_ref().is_some_and(separator){
            return Some(JumpEntry{label:String::new(),target:String::new(),arguments:None,appid:appid.to_owned(),kind:JumpKind::Separator,category,private});
        }
        let mut path=[0u16;4096];let mut args=[0u16;4096];
        let _=unsafe{link.GetPath(&mut path,ptr::null_mut(),0)};
        let _=unsafe{link.GetArguments(&mut args)};
        let mut target=buffer_string(&path);
        if target.is_empty(){
            if let Ok(pidl)=unsafe{link.GetIDList()}{
                let shell:windows::core::Result<IShellItem>=unsafe{SHCreateItemFromIDList(pidl)};
                if let Ok(shell)=shell{target=display(&shell,SIGDN_DESKTOPABSOLUTEPARSING).unwrap_or_default();}
                unsafe{CoTaskMemFree(Some(pidl.cast()))};
            }
        }
        if target.is_empty(){return None;}
        let label=store.as_ref().and_then(|s|property_string(s,"System.Title")).map(|s|indirect(&s))
            .unwrap_or_else(||Path::new(&target).file_name().map(|n|n.to_string_lossy().into_owned()).unwrap_or_else(||target.clone()));
        (label,target,Some(buffer_string(&args)))
    }else{return None;};
    Some(JumpEntry{label,target,arguments,appid:appid.into(),kind,category,private})
}
type RawGroups=Vec<(String,JumpKind,u32,IObjectArray,bool)>;
fn groups(appid:&str,max:u32)->RawGroups{
    let mut out=Vec::new();
    let auto=Automatic::new(appid);
    let custom=custom(appid);
    if let Some(pins)=auto.as_ref().and_then(|a|a.get(0,max)){out.push(("已固定".into(),JumpKind::Pinned,0,pins,true));}
    let mut categories=0;
    if let Some(c)=&custom{
        if unsafe{(vtable::<Custom>(c).get_category_count)(c.as_raw(),&mut categories)}.is_err(){categories=0;}
        let mut tasks=None;
        for index in 0..categories.min(100){
            let mut cat=Category{kind:0,name_or_subtype:0,count:0,pad:[0;10]};
            if unsafe{(vtable::<Custom>(c).get_category)(c.as_raw(),index,1,&mut cat)}.is_err(){continue;}
            match cat.kind {
                0=>{
                    let name=text(PWSTR(cat.name_or_subtype as *mut u16)).map(|s|indirect(&s));
                    if let (Some(name),Some(items))=(name,custom_get(c,index)){out.push((name,JumpKind::Custom,index,items,true));}
                }
                1=>{
                    let (kind,label,list_type)=match cat.name_or_subtype as i32{1=>(JumpKind::Frequent,"常用",2),2=>(JumpKind::Recent,"最近",1),_=>continue};
                    if let Some(items)=auto.as_ref().and_then(|a|a.get(list_type,max)){out.push((label.into(),kind,index,items,true));}
                }
                2=>if tasks.is_none(){tasks=Some(index);},
                _=>{},
            }
        }
        if let Some(index)=tasks{
            if let Some(items)=custom_get(c,index){out.push(("任务".into(),JumpKind::Tasks,index,items,true));}
        }
    }
    if categories==0{
        if let Some(items)=auto.as_ref().and_then(|a|a.get(1,max)){out.push(("最近".into(),JumpKind::Recent,0,items,true));}
    }
    if auto.is_none(){
        if let Ok(lists)=unsafe{CoCreateInstance::<_,IApplicationDocumentLists>(&ApplicationDocumentLists,None,CLSCTX_INPROC_SERVER)}{
            let id=wide(appid);
            if unsafe{lists.SetAppID(PCWSTR(id.as_ptr()))}.is_ok(){
                for (list_type,kind,label) in [(ADLT_RECENT,JumpKind::Recent,"最近"),(ADLT_FREQUENT,JumpKind::Frequent,"常用")]{
                    if let Ok(items)=unsafe{lists.GetList::<IObjectArray>(list_type,max)}{out.push((label.into(),kind,0,items,false));}
                }
            }
        }
    }
    out
}
pub fn jumps(appid:String,max:u32)->Result<Vec<(String,Vec<JumpEntry>)>,String>{
    let _apartment=Apartment::new()?;
    if appid.is_empty(){return Err("应用模型 ID 不可用".into());}
    let max=max.clamp(1,40);
    let mut output=Vec::new();let mut seen=HashSet::new();let mut remaining=max;
    for (label,kind,cat,rows,private) in groups(&appid,max){
        let mut group=Vec::new();
        for i in 0..unsafe{rows.GetCount()}.unwrap_or(0).min(500){
            let Ok(obj)=(unsafe{rows.GetAt::<IUnknown>(i)})else{continue;};
            let Some(row)=entry(&obj,&appid,kind,cat,private)else{continue;};
            if row.kind==JumpKind::Separator{group.push(row);continue;}
            if kind!=JumpKind::Tasks&&!seen.insert(row.identity()){continue;}
            if kind!=JumpKind::Pinned&&kind!=JumpKind::Tasks{
                if remaining==0{continue;}
                remaining-=1;
            }
            group.push(row);
        }
        if group.iter().any(|r|r.kind!=JumpKind::Separator){output.push((label,group));}
    }
    Ok(output)
}
pub fn edit_jump(row:JumpEntry,op:JumpEdit)->Result<(),String>{
    let _apartment=Apartment::new()?;
    if (!row.private&&op!=JumpEdit::Remove)||matches!(row.kind,JumpKind::Tasks|JumpKind::Separator){return Err("该跳转项不能通过当前系统接口编辑".into());}
    for (_,kind,cat,items,private) in groups(&row.appid,40){
        if kind!=row.kind||cat!=row.category||private!=row.private{continue;}
        for i in 0..unsafe{items.GetCount()}.unwrap_or(0).min(500){
            let Ok(obj)=(unsafe{items.GetAt::<IUnknown>(i)})else{continue;};
            if !entry(&obj,&row.appid,kind,cat,private).is_some_and(|item|item.identity()==row.identity()){continue;}
            if !private&&op==JumpEdit::Remove{
                let dest:IApplicationDestinations=result(unsafe{CoCreateInstance(&ApplicationDestinations,None,CLSCTX_INPROC_SERVER)})?;
                result(unsafe{dest.SetAppID(PCWSTR(wide(&row.appid).as_ptr()))})?;
                return result(unsafe{dest.RemoveDestination(&obj)});
            }
            if op==JumpEdit::Remove&&kind==JumpKind::Custom{
                let c=custom(&row.appid).ok_or("自定义跳转列表接口不可用")?;
                return result(unsafe{(vtable::<Custom>(&c).remove)(c.as_raw(),obj.as_raw())}.ok());
            }
            let a=Automatic::new(&row.appid).ok_or("自动跳转列表接口不可用")?;
            return a.edit(&obj,op);
        }
    }
    Err("该跳转项已变化，请重新打开列表".into())
}

pub fn open_jump(row:JumpEntry)->Result<(),String>{
    use windows::{core::PCSTR,Win32::UI::WindowsAndMessaging::{CreatePopupMenu,DestroyMenu,GetMenuDefaultItem,GET_MENU_DEFAULT_ITEM_FLAGS,HMENU}};
    let _apartment=Apartment::new()?;
    for (_,kind,cat,items,private) in groups(&row.appid,40){
        if kind!=row.kind||cat!=row.category||private!=row.private{continue;}
        for i in 0..unsafe{items.GetCount()}.unwrap_or(0).min(500){
            let Ok(obj)=(unsafe{items.GetAt::<IUnknown>(i)})else{continue;};
            if !entry(&obj,&row.appid,kind,cat,private).is_some_and(|item|item.identity()==row.identity()){continue;}
            if let Ok(item)=obj.cast::<IShellItem>(){
                let id=result(unsafe{SHGetIDListFromObject(&item)})?;
                let mut exec=SHELLEXECUTEINFOW{cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>()as u32,
                    fMask:SEE_MASK_IDLIST|SEE_MASK_FLAG_LOG_USAGE,lpIDList:id.cast(),nShow:1,..Default::default()};
                let res=result(unsafe{ShellExecuteExW(&mut exec)});
                unsafe{CoTaskMemFree(Some(id.cast()))};
                return res;
            }
            if let Ok(link)=obj.cast::<IShellLinkW>(){
                let mut menu=obj.cast::<IContextMenu>().ok();
                let mut activation=None;
                if let Ok(store)=link.cast::<IPropertyStore>(){
                    if let Some(id)=property_string(&store,"System.AppUserModel.ID"){
                        let target=wide(&format!("shell:AppsFolder\\{id}"));
                        let shell:windows::core::Result<IShellItem2>=unsafe{SHCreateItemFromParsingName(PCWSTR(target.as_ptr()),None)};
                        if let Ok(shell)=shell{
                            let mut key=PROPERTYKEY::default();
                            let modern=unsafe{PSGetPropertyKeyFromName(windows::core::w!("System.AppUserModel.HostEnvironment"),&mut key)}.is_ok()
                                &&unsafe{shell.GetUInt32(&key)}.is_ok_and(|n|n!=0);
                            if modern{
                                if let Ok(context)=unsafe{shell.BindToHandler::<_,IContextMenu>(None,&BHID_SFUIObject)}{
                                    menu=Some(context);
                                    activation=property_string(&store,"System.AppUserModel.ActivationContext").map(|s|wide(&s));
                                }
                            }
                        }
                    }
                }
                if let Some(menu)=menu{
                    struct Popup(HMENU);
                    impl Drop for Popup{fn drop(&mut self){let _=unsafe{DestroyMenu(self.0)};}}
                    let popup=Popup(result(unsafe{CreatePopupMenu()})?);
                    result(unsafe{menu.QueryContextMenu(popup.0,0,1,1000,CMF_DEFAULTONLY)}.ok())?;
                    let id=unsafe{GetMenuDefaultItem(popup.0,0,GET_MENU_DEFAULT_ITEM_FLAGS(0))};
                    if !(1..=1000).contains(&id){return Err("跳转项没有默认打开命令".into());}
                    let offset=(id-1)as usize;
                    let info=CMINVOKECOMMANDINFOEX{
                        cbSize:std::mem::size_of::<CMINVOKECOMMANDINFOEX>()as u32,
                        fMask:SEE_MASK_FLAG_LOG_USAGE|SEE_MASK_UNICODE,lpVerb:PCSTR(offset as *const u8),
                        lpVerbW:PCWSTR(offset as *const u16),lpParametersW:activation.as_ref().map_or(PCWSTR::null(),|s|PCWSTR(s.as_ptr())),
                        nShow:1,..Default::default()
                    };
                    return result(unsafe{menu.InvokeCommand((&info as *const CMINVOKECOMMANDINFOEX).cast())});
                }
                return Err("Shell 跳转快捷方式未提供原始打开命令".into());
            }
        }
    }
    Err("该跳转项已变化，请重新打开列表".into())
}
