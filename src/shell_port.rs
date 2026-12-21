//! Windows Shell adapter for the Open-Shell data model. All COM objects remain
//! inside their apartment; only plain Rust data is passed to GPUI.
use crate::platform;
use ruststart::{config_dir, Entry, Kind};
use ruststart::openshell::{menu_history::{PinFolders,PinnedMode},programs_tree::{self,ProgramItem,ShellProgram,SavedOrder},runtime_settings::RuntimeSettings};
use std::{collections::{HashMap,HashSet},fs,path::{Path,PathBuf}};
use windows::{core::{GUID,Interface,PCWSTR,PWSTR,w},
    Win32::{Foundation::PROPERTYKEY,System::{SystemServices::SFGAO_FLAGS,Com::{CoInitializeEx,CoUninitialize,CoTaskMemFree,CoCreateInstance,COINIT_MULTITHREADED,CLSCTX_INPROC_SERVER,CLSCTX_LOCAL_SERVER,IPersistFile}},
    UI::Shell::{*,PropertiesSystem::PSGetPropertyKeyFromName}}};

pub(crate) fn result<T>(r:windows::core::Result<T>)->Result<T,String>{r.map_err(|e|e.to_string())}
pub(crate) struct Apartment(bool);
impl Apartment {
    pub(crate) fn new()->Result<Self,String>{
        let hr=unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)};
        // GPUI may already own an STA on its UI thread.
        if hr.0 as u32==0x80010106 {return Ok(Self(false));}
        result(hr.ok())?;Ok(Self(true))
    }
}
impl Drop for Apartment{fn drop(&mut self){if self.0{unsafe{CoUninitialize()}}}}
pub(crate) fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
pub(crate) fn text(p:PWSTR)->Option<String>{
    if p.0.is_null(){return None;}
    let s=unsafe{p.to_string().ok()};
    unsafe{CoTaskMemFree(Some(p.0.cast()))};s
}
pub(crate) fn display(item:&IShellItem,kind:SIGDN)->Option<String>{text(unsafe{item.GetDisplayName(kind)}.ok()?)}
fn parse(target:&str)->Result<IShellItem,String>{
    if target.contains('\0'){return Err("无效的 Shell 目标".into());}
    result(unsafe{SHCreateItemFromParsingName(PCWSTR(wide(target).as_ptr()),None)})
}
fn folder(id:&GUID)->Result<IShellItem,String>{result(unsafe{SHGetKnownFolderItem(id,KF_FLAG_DEFAULT,None)})}
fn folder_path(id:&GUID)->Result<PathBuf,String>{
    let p=result(unsafe{SHGetKnownFolderPath(id,KF_FLAG_DEFAULT,None)})?;
    text(p).map(PathBuf::from).ok_or("无法读取已知文件夹".into())
}

fn known(name:&str)->Option<GUID>{
    Some(match name {
        "FOLDERID_AdminTools"=>FOLDERID_AdminTools,"FOLDERID_CommonAdminTools"=>FOLDERID_CommonAdminTools,
        "FOLDERID_CommonPrograms"=>FOLDERID_CommonPrograms,"FOLDERID_CommonStartup"=>FOLDERID_CommonStartup,
        "FOLDERID_ComputerFolder"=>FOLDERID_ComputerFolder,"FOLDERID_ConnectionsFolder"=>FOLDERID_ConnectionsFolder,
        "FOLDERID_ControlPanelFolder"=>FOLDERID_ControlPanelFolder,"FOLDERID_Desktop"=>FOLDERID_Desktop,
        "FOLDERID_Documents"=>FOLDERID_Documents,"FOLDERID_DocumentsLibrary"=>FOLDERID_DocumentsLibrary,
        "FOLDERID_Downloads"=>FOLDERID_Downloads,"FOLDERID_Favorites"=>FOLDERID_Favorites,"FOLDERID_Fonts"=>FOLDERID_Fonts,
        "FOLDERID_Libraries"=>FOLDERID_Libraries,"FOLDERID_Links"=>FOLDERID_Links,"FOLDERID_Music"=>FOLDERID_Music,
        "FOLDERID_MusicLibrary"=>FOLDERID_MusicLibrary,"FOLDERID_NetworkFolder"=>FOLDERID_NetworkFolder,
        "FOLDERID_Pictures"=>FOLDERID_Pictures,"FOLDERID_PicturesLibrary"=>FOLDERID_PicturesLibrary,
        "FOLDERID_PrintersFolder"=>FOLDERID_PrintersFolder,"FOLDERID_Programs"=>FOLDERID_Programs,
        "FOLDERID_Recent"=>FOLDERID_Recent,"FOLDERID_RecordedTVLibrary"=>FOLDERID_RecordedTVLibrary,
        "FOLDERID_Startup"=>FOLDERID_Startup,"FOLDERID_UsersFiles"=>FOLDERID_UsersFiles,
        "FOLDERID_Videos"=>FOLDERID_Videos,"FOLDERID_VideosLibrary"=>FOLDERID_VideosLibrary,
        _=>return None,
    })
}
/// The same read-only system restrictions used by Open-Shell's UpdateStdOptions.
fn restricted(policy:RESTRICTIONS)->bool{(unsafe{SHRestricted(policy)})!=0}
pub fn control_panel_allowed()->bool{!restricted(REST_NOCONTROLPANEL)&&!restricted(REST_NOSETFOLDERS)}
fn remote_session()->bool{
    (unsafe{windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_REMOTESESSION)})!=0
}
fn flyout_option(name:&str)->bool{
    use windows::Win32::System::Registry::*;
    let mut value=1u32;let mut size=4u32;
    let status=unsafe{RegGetValueW(HKEY_LOCAL_MACHINE,w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FlyoutMenuSettings"),PCWSTR(wide(name).as_ptr()),RRF_RT_REG_DWORD,None,Some((&mut value as *mut u32).cast()),Some(&mut size))};
    status!=windows::Win32::Foundation::ERROR_SUCCESS||value!=0
}
pub fn command_available(command:&str,settings:&RuntimeSettings)->bool{
    let flyout=match command{"lock"=>Some("ShowLockOption"),"sleep"=>Some("ShowSleepOption"),"hibernate"=>Some("ShowHibernateOption"),_=>None};
    if flyout.is_some_and(|name|!flyout_option(name)){return false;}
    if matches!(command,"shutdown_noupdate"|"restart_noupdate")&&!updates_available(settings){return false;}
    match command{
        "run"=>!restricted(REST_NORUN),
        "logoff"=>!restricted(REST_STARTMENULOGOFF),
        "disconnect"=>remote_session()&&!restricted(REST_NODISCONNECT),
        "windows_security"=>remote_session(),
        "shutdown"|"restart"|"shutdown_noupdate"|"restart_noupdate"|"shutdown_box"|"sleep"|"hibernate"=>
            !restricted(REST_NOCLOSE)&&(!remote_session()||settings.boolean("RemoteShutdown",false)),
        "undock"=>!restricted(REST_NOSMEJECTPC),
        "search_computers"=>!restricted(REST_HASFINDCOMPUTERS),
        "help"=>!restricted(REST_NOSMHELP),
        "taskbar_settings"=>!restricted(REST_NOSETTASKBAR),
        "programs_features"|"control_panel"|"pc_settings"=>control_panel_allowed(),
        "menu_settings"=>settings.boolean("EnableSettings",true),
        _=>true,
    }
}
pub fn power_available(power:ruststart::openshell::commands::PowerCommand,settings:&RuntimeSettings)->bool{
    use ruststart::openshell::commands::PowerCommand::*;
    command_available(match power{
        Lock=>"lock",Sleep=>"sleep",Hibernate=>"hibernate",LogOff=>"logoff",Restart=>"restart",
        Shutdown=>"shutdown",RestartNoUpdate=>"restart_noupdate",ShutdownNoUpdate=>"shutdown_noupdate",
        SwitchUser=>"switch_user",Disconnect=>"disconnect",MonitorOff=>"monitor_off",ShutdownDialog=>"shutdown_box",
    },settings)
}
pub fn known_targets(names:&[String])->Result<Vec<String>,String>{
    let _apartment=Apartment::new()?;
    let mut targets=Vec::new();
    for name in names {
        if name.starts_with("FOLDERID_Common")&&restricted(REST_NOCOMMONGROUPS){continue;}
        if let Some(id)=known(name) {
            if let Ok(item)=folder(&id) {
                if let Some(target)=display(&item,SIGDN_DESKTOPABSOLUTEPARSING){targets.push(target);}
            }
        }
    }
    if targets.is_empty(){Err("当前系统不提供该 Shell 文件夹".into())}else{Ok(targets)}
}

#[derive(Clone,Debug)]
pub struct Node {
    pub item:ProgramItem,
    pub icon:Option<PathBuf>,
    pub appid:Option<String>,
    pub folder_target:Option<String>,
}
impl Node{
    pub fn target(&self)->&str{&self.item.primary.target}
    pub fn name(&self)->&str{&self.item.primary.display_name}
    pub fn folder(&self)->bool{self.item.primary.is_folder}
    pub fn roots(&self)->Vec<String>{
        if self.item.is_apps_folder{return vec!["shell:AppsFolder".into()];}
        if let Some(target)=&self.folder_target{return vec![target.clone()];}
        std::iter::once(self.target().to_owned()).chain(self.item.secondary.iter().map(|s|s.target.clone())).collect()
    }
}
#[derive(Default)]
pub struct Catalog{
    pub pinned:Vec<Node>,pub programs:Vec<Node>,pub apps:Vec<Node>,pub search:Vec<Node>,pub settings:Vec<Node>,pub frequent:Vec<Node>,
    pub warnings:Vec<String>,
    pub new_targets:HashSet<String>,
    pub modern_settings:Vec<ruststart::openshell::modern_settings::ModernSetting>,
    pub search_scopes:Vec<ruststart::openshell::search_groups::Scope>,
}
fn appid(item:&IShellItem)->Option<String>{
    let item:IShellItem2=item.cast().ok()?;
    let mut key=PROPERTYKEY::default();
    unsafe{PSGetPropertyKeyFromName(w!("System.AppUserModel.ID"),&mut key)}.ok()?;
    text(unsafe{item.GetString(&key)}.ok()?).filter(|s|!s.is_empty())
}
fn node(item:&IShellItem,in_programs:bool,modern_container:bool,eager:bool)->Option<(ShellProgram,Option<PathBuf>,Option<String>)>{
    let mut name=display(item,SIGDN_NORMALDISPLAY)?;
    if name.is_empty()||name.starts_with("@{"){return None;}
    let target=display(item,SIGDN_DESKTOPABSOLUTEPARSING)?;
    let relative=display(item,SIGDN_PARENTRELATIVEPARSING).unwrap_or_else(||name.clone());
    // The identity suffix disambiguates identically named pins on disk, not in the UI.
    if ruststart::config_dir().ok().is_some_and(|root|Path::new(&target).parent()==Some(root.join("Pinned").as_path())) {
        if let Some((prefix,suffix))=name.rsplit_once(" ["){
            if suffix.len()==9 && suffix.ends_with(']') && suffix[..8].bytes().all(|b|b.is_ascii_hexdigit()) {name=prefix.to_owned();}
        }
    }
    // SFGAO_FOLDER and SFGAO_HIDDEN, matching ProgramsTree.cpp.
    let flags=unsafe{item.GetAttributes(SFGAO_FLAGS(0x2000_0000|0x0008_0000))}.ok()?.0;
    let appid=appid(item).or_else(||modern_container.then(||relative.clone()));
    let is_modern=appid.as_ref().is_some_and(|id|id.contains('!'));
    let program=ShellProgram{target:target.clone(),display_name:name,relative_parsing_name:relative,
        is_folder:flags&0x2000_0000!=0&&!modern_container,hidden:flags&0x0008_0000!=0,is_modern,
        is_desktop_app:appid.as_deref()==Some("Microsoft.Windows.Desktop"),is_new:false,in_programs};
    if program.hidden{return None;}
    let icon=if eager{platform::icon_for_target(&target)}else{platform::cached_icon(&target)};
    Some((program,icon,appid))
}
type RawNode=(ShellProgram,Option<PathBuf>,Option<String>);
fn enumerate(item:&IShellItem,in_programs:bool,modern:bool,eager:bool)->Result<Vec<RawNode>,String>{
    let e:IEnumShellItems=result(unsafe{item.BindToHandler(None,&BHID_EnumItems)})?;
    let mut rows=Vec::new();
    loop {
        let mut row=[None];let mut count=0;
        result(unsafe{e.Next(&mut row,Some(&mut count))})?;
        if count==0{break;}
        if let Some(item)=row[0].take(){if let Some(n)=node(&item,in_programs,modern,eager){rows.push(n);}}
    }
    Ok(rows)
}
pub fn compare_names(a:&str,b:&str,numeric:bool)->std::cmp::Ordering{
    if numeric{
        let a=wide(a);let b=wide(b);
        unsafe{StrCmpLogicalW(PCWSTR(a.as_ptr()),PCWSTR(b.as_ptr()))}.cmp(&0)
    }else{
        // Windows ordinal case-insensitive comparison; retain Unicode names.
        let a=wide(a);let b=wide(b);
        let result=unsafe{windows::Win32::Globalization::CompareStringOrdinal(&a[..a.len()-1],&b[..b.len()-1],true)};
        result.0.cmp(&2)
    }
}
fn list(roots:&[String],in_programs:bool,modern:bool,settings:&RuntimeSettings,order_key:&str)->Result<Vec<Node>,String>{
    let mut data=HashMap::new();
    let mut sources=Vec::new();
    for target in roots {
        let mut source=Vec::new();
        match parse(target).and_then(|f|enumerate(&f,in_programs,modern,!settings.boolean("DelayIcons",true))){
            Ok(rows)=>for (mut p,icon,appid) in rows{
                let path=Path::new(&p.target);
                let linked=if !modern&&settings.boolean("ExpandFolderLinks",true)&&path.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")){
                    shortcut_target(path).filter(|p|p.is_dir()).map(|p|p.to_string_lossy().into_owned())
                }else{None};
                if linked.is_some(){p.is_folder=true;}
                data.insert(p.target.clone(),(icon,appid,linked));source.push(p);
            },
            Err(e) if roots.len()==1=>return Err(e),
            Err(_)=>{},
        }
        sources.push(source);
    }
    let mut iter=sources.into_iter();
    let mut merged=programs_tree::merge_programs(iter.next().unwrap_or_default(),iter.next().unwrap_or_default(),true,settings.boolean("HideProgramsMetro",false)&&!modern);
    // Preserve other shell roots if a custom menu provides more than two.
    for more in iter {merged.extend(programs_tree::merge_programs(more,[],false,false));}
    let order=settings.order.get(order_key).map(|h|SavedOrder::from_hashes(h.clone())).unwrap_or_default();
    programs_tree::sort_programs(&mut merged,&order,settings.boolean("FoldersFirst",false),|a,b|{
        let cmp=compare_names(a,b,settings.boolean("NumericSort",true));
        if order_key=="pinned"&&settings.boolean("MainSortZA",false){cmp.reverse()}else{cmp}
    });
    Ok(merged.into_iter().map(|item|{let(icon,appid,folder_target)=data.remove(&item.primary.target).unwrap_or_default();Node{item,icon,appid,folder_target}}).collect())
}
pub fn children(roots:Vec<String>,settings:RuntimeSettings)->Result<Vec<Node>,String>{
    let _apartment=Apartment::new()?;
    let modern=roots.first().is_some_and(|s|s.eq_ignore_ascii_case("shell:AppsFolder"));
    let key=roots.first().cloned().unwrap_or_default();
    if roots.len()==1&&folder_path(&FOLDERID_Recent).ok().is_some_and(|p|p==Path::new(&key)){
        return recent_documents(Path::new(&key),settings.integer("MaxRecentDocuments",15),settings.integer("SortRecentDocuments",0),settings.boolean("NumericSort",true));
    }
    list(&roots,false,modern,&settings,&key)
}
fn recent_documents(directory:&Path,maximum:i64,sort:i64,numeric:bool)->Result<Vec<Node>,String>{
    // MenuContainer.cpp: recent links sorted by link write time; only files.
    if maximum<=0{return Ok(Vec::new());}
    let mut links=fs::read_dir(directory).map_err(|e|e.to_string())?.flatten()
        .filter_map(|entry|{let path=entry.path();if !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")){return None;}
            Some((entry.metadata().ok()?.modified().ok()?,path))}).collect::<Vec<_>>();
    links.sort_by(|a,b|b.0.cmp(&a.0));
    let mut rows=Vec::new();
    for (_,path) in links{
        let Some(target)=shortcut_target(&path).filter(|target|target.is_file())else{continue;};
        let extension=target.extension().map(|e|e.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(item)=parse(&path.to_string_lossy())else{continue;};
        let Some((program,icon,appid))=node(&item,false,false,true)else{continue;};
        if program.display_name.to_lowercase().ends_with(".lnk"){continue;}
        if let Some(item)=programs_tree::merge_programs([program],[],false,false).pop(){
            rows.push((Node{item,icon,appid,folder_target:None},extension));
            if rows.len()>=maximum.min(1000)as usize{break;}
        }
    }
    // The newest links are selected first, then displayed in the configured
    // name/extension order; date mode preserves newest-first.
    if sort!=2{rows.sort_by(|(a,ae),(b,be)|{
        let by_ext=if sort==1{compare_names(ae,be,numeric)}else{std::cmp::Ordering::Equal};
        by_ext.then_with(||compare_names(a.name(),b.name(),numeric))
    });}
    Ok(rows.into_iter().map(|(node,_)|node).collect())
}
pub fn path_search(query:&str,subword:bool,cancel:&std::sync::atomic::AtomicU64,request:u64)->Vec<Entry>{
    use std::sync::atomic::Ordering;
    let Some(path)=std::env::var_os("PATH")else{return Vec::new();};
    let mut seen=HashSet::new();let mut seen_dirs=HashSet::new();let mut out=Vec::new();
    let apartment=Apartment::new();if apartment.is_err(){return out;}
    for directory in std::env::split_paths(&path){
        if !directory.is_absolute()||!seen_dirs.insert(directory.to_string_lossy().to_lowercase()){continue;}
        let Ok(files)=fs::read_dir(directory)else{continue;};
        for entry in files.flatten(){
            if cancel.load(Ordering::Acquire)!=request||out.len()>=50{return out;}
            let path=entry.path();
            if !path.extension().is_some_and(|e|["exe","com","bat","cmd","msc","lnk","url"].iter().any(|x|e.eq_ignore_ascii_case(x))){continue;}
            let Some(stem)=path.file_stem().and_then(|s|s.to_str())else{continue;};
            let name=path.file_name().and_then(|s|s.to_str()).unwrap_or(stem);
            if !ruststart::openshell::search_match::matches(query,stem,subword)&&!ruststart::openshell::search_match::matches(query,name,subword){continue;}
            let target=path.to_string_lossy().into_owned();
            if !seen.insert(target.to_lowercase()){continue;}
            let name=parse(&target).ok().and_then(|i|display(&i,SIGDN_NORMALDISPLAY)).unwrap_or_else(||stem.to_owned());
            out.push(Entry{name,target:target.clone(),kind:Kind::App,icon:platform::icon_for_target(&target)});
        }
    }
    out
}
pub(crate) fn expand_environment(value:&str)->Result<String,String>{
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let input=wide(value);
    let count=unsafe{ExpandEnvironmentStringsW(PCWSTR(input.as_ptr()),None)}as usize;
    if count==0||count>32768{return Err("无法展开环境变量".into());}
    let mut data=vec![0u16;count];
    let len=unsafe{ExpandEnvironmentStringsW(PCWSTR(input.as_ptr()),Some(&mut data))}as usize;
    if len==0||len>data.len(){return Err("无法展开环境变量".into());}
    Ok(String::from_utf16_lossy(&data[..len.saturating_sub(1)]))
}
fn dedicated_pins(settings:&RuntimeSettings)->Result<PathBuf,String>{
    let default=config_dir().map_err(|e|e.to_string())?.join("Pinned");
    let Some(configured)=settings.text("PinnedItemsPath").filter(|p|!p.trim().is_empty())else{return Ok(default);};
    let path=PathBuf::from(expand_environment(&configured)?);
    if !path.is_absolute()||path.file_name().is_none(){return Err("固定目录必须为完整的非根目录路径".into());}
    if let Ok(source)=expand_environment(&ruststart::openshell::registry_policy::source_pin_path()){
        let source=PathBuf::from(source);
        let comparable=|p:&Path|p.canonicalize().unwrap_or_else(|_|p.to_path_buf()).to_string_lossy().to_lowercase();
        if comparable(&path)==comparable(&source){return Err("请使用独立固定目录；可从设置中复制原 Open-Shell 固定项".into());}
    }
    Ok(path)
}
fn pin_folders(settings:&RuntimeSettings)->Result<PinFolders,String>{
    Ok(PinFolders{user_start_menu:folder_path(&FOLDERID_StartMenu)?,common_start_menu:folder_path(&FOLDERID_CommonStartMenu).ok(),
        dedicated:dedicated_pins(settings)?})
}
pub fn watch_roots(settings:&RuntimeSettings)->Result<Vec<PathBuf>,String>{
    let _apartment=Apartment::new()?;
    let pins=pin_folders(settings)?;
    fs::create_dir_all(&pins.dedicated).map_err(|e|e.to_string())?;
    Ok(std::iter::once(pins.user_start_menu).chain(pins.common_start_menu).chain([pins.dedicated]).collect())
}
pub fn migrate_source_pins()->Result<(usize,usize),String>{
    let source=PathBuf::from(expand_environment(&ruststart::openshell::registry_policy::source_pin_path())?);
    let destination=config_dir().map_err(|e|e.to_string())?.join("Pinned");
    ruststart::openshell::menu_history::copy_pins(&source,&destination).map_err(|e|e.to_string())
}
fn roots_to_strings(r:ruststart::openshell::menu_history::MenuRoots)->Vec<String>{
    std::iter::once(r.primary).chain(r.secondary).map(|p|p.to_string_lossy().into_owned()).collect()
}
fn library_scopes()->Result<Vec<ruststart::openshell::search_groups::Scope>,String>{
    use ruststart::openshell::search_groups::Scope;
    let libraries=folder(&FOLDERID_Libraries)?;
    let entries:IEnumShellItems=result(unsafe{libraries.BindToHandler(None,&BHID_EnumItems)})?;
    let mut scopes=Vec::new();
    loop{
        let mut row=[None];let mut count=0;
        result(unsafe{entries.Next(&mut row,Some(&mut count))})?;
        if count==0{break;}
        let Some(item)=row[0].take()else{continue;};
        let Some(name)=display(&item,SIGDN_NORMALDISPLAY)else{continue;};
        let Ok(library):Result<IShellLibrary,_>=(unsafe{CoCreateInstance(&ShellLibrary,None,CLSCTX_INPROC_SERVER)})else{continue;};
        if unsafe{library.LoadLibraryFromItem(&item,0)}.is_err(){continue;}
        let Ok(folders):Result<IShellItemArray,_>=(unsafe{library.GetFolders(LFF_FORCEFILESYSTEM)})else{continue;};
        let mut roots=Vec::new();
        for index in 0..unsafe{folders.GetCount()}.unwrap_or(0){
            if let Ok(folder)=unsafe{folders.GetItemAt(index)}{
                if let Some(path)=display(&folder,SIGDN_FILESYSPATH){roots.push(path);}
            }
        }
        if !roots.is_empty(){scopes.push(Scope{name,roots});}
    }
    Ok(scopes)
}
pub fn discover(settings:RuntimeSettings)->Result<Catalog,String>{
    let _apartment=Apartment::new()?;
    let mut catalog=Catalog::default();
    if settings.boolean("SearchCategories",true){catalog.search_scopes=library_scopes().unwrap_or_default();}
    let pins=pin_folders(&settings)?;
    if settings.pinned_mode()==PinnedMode::DedicatedFolder{fs::create_dir_all(&pins.dedicated).map_err(|e|e.to_string())?;}
    let roots=roots_to_strings(pins.menu_roots(settings.pinned_mode(),false,!restricted(REST_NOCOMMONGROUPS)));
    let program_roots=known_targets(&["FOLDERID_Programs".into(),"FOLDERID_CommonPrograms".into()])?;
    match list(&roots,false,false,&settings,"pinned"){
        Ok(v)=>catalog.pinned=v.into_iter().filter(|n|!n.roots().iter().any(|r|program_roots.iter().any(|p|p.eq_ignore_ascii_case(r)))).collect(),
        Err(e)=>catalog.warnings.push(e),
    }
    match list(&program_roots,true,false,&settings,"programs"){Ok(v)=>catalog.programs=v,Err(e)=>catalog.warnings.push(e)}
    match list(&["shell:AppsFolder".into()],false,true,&settings,"apps"){Ok(v)=>catalog.apps=v,Err(e)=>catalog.warnings.push(e)}
    if control_panel_allowed()&&let Ok(roots)=known_targets(&["FOLDERID_ControlPanelFolder".into()]){
        match list(&roots,false,false,&settings,"control-panel"){
            Ok(v)=>catalog.settings=v,Err(e)=>catalog.warnings.push(e),
        }
    }
    if settings.boolean("SearchMetroSettings",true)&&control_panel_allowed(){
        match crate::modern_port::discover(){Ok(rows)=>catalog.modern_settings=rows,Err(e)=>catalog.warnings.push(format!("现代设置清单读取失败：{e}"))}
    }
    // Shell identities, not a hardcoded twelve-app sample.
    catalog.search=catalog.apps.clone();
    let mut seen:HashSet<String>=catalog.search.iter().map(|n|n.target().to_lowercase()).collect();
    let mut todo:Vec<(Node,usize)>=catalog.programs.iter().cloned().map(|n|(n,0)).collect();
    let mut folders=HashSet::new();
    while let Some((n,depth))=todo.pop(){
        if n.folder()&&n.folder_target.is_none(){
            if depth<10&&folders.insert(n.target().to_lowercase()){
                if let Ok(items)=list(&n.roots(),false,false,&settings,n.target()){todo.extend(items.into_iter().map(|n|(n,depth+1)));}
            }
        }else if seen.insert(n.target().to_lowercase()){catalog.search.push(n);}
    }
    catalog.new_targets=new_targets(&catalog,&settings);
    mark_new(&mut catalog.programs,&catalog.new_targets);mark_new(&mut catalog.apps,&catalog.new_targets);mark_new(&mut catalog.search,&catalog.new_targets);
    if settings.integer("RecentPrograms",1)==2||settings.boolean("SearchTrack",true) {
        match frequent(&catalog,&settings){
            Ok(items)=>catalog.frequent=items,
            Err(e)=>catalog.warnings.push(format!("无法读取常用程序：{e}")),
        }
    }
    Ok(catalog)
}
fn pin_root(settings:&RuntimeSettings)->Result<PathBuf,String>{
    let roots=pin_folders(settings)?;
    Ok(if settings.pinned_mode()==PinnedMode::DedicatedFolder{roots.dedicated}else{roots.user_start_menu})
}
pub fn pin_path(path:&Path,settings:&RuntimeSettings)->Result<(),String>{
    if !path.is_absolute()||(!path.is_file()&&!path.is_dir()){return Err("仅支持存在的本地文件或文件夹".into());}
    let _apartment=Apartment::new()?;
    let item=parse(&path.to_string_lossy())?;
    let (program,icon,appid)=node(&item,false,false,true).ok_or("无法解析 Shell 项目")?;
    let item=programs_tree::merge_programs([program],[],false,false).pop().ok_or("项目不能固定")?;
    pin(&Node{item,icon,appid,folder_target:None},settings)
}
pub fn pin(n:&Node,settings:&RuntimeSettings)->Result<(),String>{
    let _apartment=Apartment::new()?;
    let root=pin_root(settings)?;fs::create_dir_all(&root).map_err(|e|e.to_string())?;
    if Path::new(n.target()).parent()==Some(root.as_path()){return Ok(());}
    let mut name:String=n.name().chars().map(|c|if c.is_control()||"<>:\"/\\|?*".contains(c){'_'}else{c}).take(80).collect();
    name=name.trim_matches([' ','.']).to_owned();if name.is_empty(){name="Application".into();}
    let hash=programs_tree::fnv_wide(n.target(),programs_tree::FNV_HASH0);
    let path=root.join(format!("{name} [{hash:08x}].lnk"));
    if path.exists(){return Ok(());}
    let source=Path::new(n.target());
    // Exact existing .lnk copy preserves arguments, working directory and icon.
    if source.is_file()&&source.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")){
        fs::copy(source,&path).map_err(|e|e.to_string())?;return Ok(());
    }
    create_shortcut(n.target(),&path)
}
fn create_shortcut(target:&str,path:&Path)->Result<(),String>{
    let item=parse(target)?;
    let pidl=result(unsafe{SHGetIDListFromObject(&item)})?;
    let result=(||{
        let link:IShellLinkW=result(unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)})?;
        result(unsafe{link.SetIDList(pidl)})?;
        let persist:IPersistFile=result(link.cast())?;
        let filename=wide(&path.to_string_lossy());
        result(unsafe{persist.Save(PCWSTR(filename.as_ptr()),true)})
    })();
    unsafe{CoTaskMemFree(Some(pidl.cast()))};result
}
pub fn unpin(n:&Node,settings:&RuntimeSettings)->Result<(),String>{
    let root=pin_root(settings)?.canonicalize().map_err(|e|e.to_string())?;
    let target=PathBuf::from(n.target());
    let canonical=target.canonicalize().map_err(|e|e.to_string())?;
    if canonical.parent()!=Some(root.as_path())||!canonical.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")||e.eq_ignore_ascii_case("url")){
        return Err("只能取消固定目录中的快捷方式；不会删除应用本体或公共目录".into());
    }
    fs::remove_file(target).map_err(|e|e.to_string())
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DropEffect{Copy,Move,Link}
/// Drop onto user-selected real folders. Shell's normal conflict and error
/// dialogs are retained; the selected mode is never inferred from a stale
/// keyboard modifier. This does not modify taskbar or Explorer preferences.
pub fn drop_files(paths:&[PathBuf],destination:&Path,effect:DropEffect)->Result<(),String>{
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
    let hr=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)};
    result(hr.ok())?;let _apartment=Apartment(true);
    if paths.is_empty(){return Ok(());}
    let root=destination.canonicalize().map_err(|e|e.to_string())?;
    if !root.is_dir(){return Err("拖放目标不是文件夹".into());}
    let mut sources=Vec::new();
    for path in paths{
        if !path.is_absolute()||!path.exists(){return Err(format!("文件路径不可用：{}",path.display()));}
        let real=path.canonicalize().map_err(|e|e.to_string())?;
        if effect!=DropEffect::Link&&(root==real||root.starts_with(&real)){return Err("不能复制或移动文件夹到自身内部".into());}
        if !sources.contains(&path){sources.push(path);}
    }
    if effect==DropEffect::Link{
        for path in sources{
            let name=path.file_stem().and_then(|s|s.to_str()).ok_or("无法确定快捷方式名称")?;
            let mut index=1;
            let dest=loop{
                let n=if index==1{format!("{name}.lnk")}else{format!("{name} ({index}).lnk")};
                let dest=destination.join(n);
                if !dest.exists(){break dest;}
                index+=1;if index>1000{return Err("已有过多同名快捷方式".into());}
            };
            // Preserve metadata when the dropped item is already a Shell Link.
            if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")){
                use std::io;
                let mut input=fs::File::open(path).map_err(|e|e.to_string())?;
                let mut output=fs::OpenOptions::new().create_new(true).write(true).open(&dest).map_err(|e|e.to_string())?;
                io::copy(&mut input,&mut output).map_err(|e|e.to_string())?;
            }else{create_shortcut(&path.to_string_lossy(),&dest)?;}
        }
        return Ok(());
    }
    let destination=parse(&destination.to_string_lossy())?;
    let operation:IFileOperation=result(unsafe{CoCreateInstance(&FileOperation,None,CLSCTX_INPROC_SERVER)})?;
    result(unsafe{operation.SetOperationFlags(FOF_ALLOWUNDO)})?;
    for source in sources{
        let item=parse(&source.to_string_lossy())?;
        if effect==DropEffect::Copy{result(unsafe{operation.CopyItem(&item,&destination,PCWSTR::null(),None)})?;}
        else{result(unsafe{operation.MoveItem(&item,&destination,PCWSTR::null(),None)})?;}
    }
    result(unsafe{operation.PerformOperations()})?;
    if result(unsafe{operation.GetAnyOperationsAborted()})?.as_bool(){Err("文件操作已取消或未全部完成".into())}else{Ok(())}
}
/// DragDrop.cpp obtains the source Shell IDataObject and delegates the
/// actual drag loop to the native Shell. The calling thread owns the STA.
fn native_drag_data(target:&str)->Result<windows::Win32::System::Com::IDataObject,String>{
    let item=parse(target)?;
    result(unsafe{item.BindToHandler(None,&BHID_DataObject)})
}
pub fn native_drag_out(target:&str)->Result<(),String>{
    use std::ffi::c_void;
    use windows::core::HRESULT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_LBUTTON};
    #[link(name="ole32")]
    unsafe extern "system"{fn OleInitialize(reserved:*mut c_void)->HRESULT;fn OleUninitialize();}
    #[link(name="shell32")]
    unsafe extern "system"{fn SHDoDragDrop(hwnd:*mut c_void,data:*mut c_void,source:*mut c_void,effects:u32,effect:*mut u32)->HRESULT;}
    struct Ole;impl Drop for Ole{fn drop(&mut self){unsafe{OleUninitialize()};}}
    result(unsafe{OleInitialize(std::ptr::null_mut())}.ok())?;
    let _ole=Ole;
    let data=native_drag_data(target)?;
    if unsafe{GetAsyncKeyState(VK_LBUTTON.0 as i32)}>=0{return Ok(());}
    let mut effect=0u32;
    // Only copy/link when dragging out of the Start menu, so an ordinary
    // drag cannot silently remove a user's original shortcut.
    result(unsafe{SHDoDragDrop(std::ptr::null_mut(),data.as_raw(),std::ptr::null_mut(),1|4,&mut effect)}.ok())
}

/// MenuCommands::CMD_NEWFOLDER/CMD_NEWSHORTCUT: create a sibling item
/// in the current real Shell directory without overwriting another entry.
pub fn create_menu_item(directory:&Path,name:&str,target:Option<&str>)->Result<(),String>{
    if !directory.is_absolute()||!directory.is_dir(){return Err("目标文件夹不存在".into());}
    if name.is_empty()||name.encode_utf16().count()>240||name.ends_with([' ','.'])||name.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c))||matches!(name,"."|".."){
        return Err("文件名无效".into());
    }
    match target{
        None=>fs::create_dir(directory.join(name)).map_err(|e|e.to_string()),
        Some(target)=>{
            if target.trim().is_empty()||target.contains('\0'){return Err("快捷方式目标无效".into());}
            let _apartment=Apartment::new()?;
            let filename=if name.to_ascii_lowercase().ends_with(".lnk"){name.to_owned()}else{format!("{name}.lnk")};
            let destination=directory.join(filename);
            // Reserve the exact filename; IPersistFile never overwrites an
            // already existing user shortcut.
            drop(fs::OpenOptions::new().write(true).create_new(true).open(&destination).map_err(|e|e.to_string())?);
            let created=create_shortcut(target,&destination);
            if created.is_err(){let _=fs::remove_file(&destination);}
            created
        }
    }
}

#[derive(Clone,Debug)]
pub enum FileEdit{Rename(String),Recycle}
pub fn editable(target:&str)->bool{
    let path=Path::new(target);
    path.is_absolute()&&path.parent().is_some()&&path.exists()
}
pub fn edit_file(target:&str,edit:FileEdit)->Result<(),String>{
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
    if !editable(target){return Err("该 Shell 项目不支持文件重命名或删除".into());}
    let hr=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)};
    result(hr.ok())?;let _apartment=Apartment(true);
    let item=parse(target)?;
    let op:IFileOperation=result(unsafe{CoCreateInstance(&FileOperation,None,CLSCTX_INPROC_SERVER)})?;
    match edit{
        FileEdit::Rename(name)=>{
            if name.is_empty()||name.len()>255||name.ends_with([' ','.'])||name.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c))||matches!(name.as_str(),"."|".."){
                return Err("文件名无效".into());
            }
            if Path::new(target).with_file_name(&name).exists()&&!Path::new(target).file_name().is_some_and(|v|v.eq_ignore_ascii_case(&name)){
                return Err("目标名称已存在，未覆盖".into());
            }
            result(unsafe{op.SetOperationFlags(FOF_ALLOWUNDO)})?;
            result(unsafe{op.RenameItem(&item,PCWSTR(wide(&name).as_ptr()),None)})?;
        }
        FileEdit::Recycle=>{
            result(unsafe{op.SetOperationFlags(FOF_ALLOWUNDO|FOFX_RECYCLEONDELETE)})?;
            result(unsafe{op.DeleteItem(&item,None)})?;
        }
    }
    result(unsafe{op.PerformOperations()})?;
    if result(unsafe{op.GetAnyOperationsAborted()})?.as_bool(){Err("文件操作已取消或未完成".into())}else{Ok(())}
}
pub fn open_location(target:&str)->Result<(),String>{
    let path=Path::new(target);
    if let Some(parent)=path.parent().filter(|p|p.is_dir()){platform::launch(&parent.to_string_lossy(),false)}
    else{Err("该 Shell 项目没有可直接打开的文件位置".into())}
}

pub use crate::jump_port::{JumpEntry,JumpKind,JumpEdit,jumps,edit_jump,open_jump};
pub fn search_entry(n:&Node)->Entry{Entry{name:n.name().into(),target:n.target().into(),kind:Kind::App,icon:n.icon.clone()}}

pub fn run_dialog()->Result<(),String>{
    if restricted(REST_NORUN){return Err("Windows 策略禁止运行对话框".into());}
    let _apartment=Apartment::new()?;
    let shell:IShellDispatch=result(unsafe{CoCreateInstance(&Shell,None,CLSCTX_INPROC_SERVER|CLSCTX_LOCAL_SERVER)})?;
    result(unsafe{shell.FileRun()})
}
pub fn windows_security()->Result<(),String>{
    if !remote_session(){return Err("Windows 安全入口仅适用于远程桌面会话".into());}
    let _apartment=Apartment::new()?;
    let shell:IShellDispatch4=result(unsafe{CoCreateInstance(&Shell,None,CLSCTX_INPROC_SERVER|CLSCTX_LOCAL_SERVER)})?;
    result(unsafe{shell.WindowsSecurity()})
}
pub fn toggle_desktop()->Result<(),String>{
    let _apartment=Apartment::new()?;
    let shell:IShellDispatch4=result(unsafe{CoCreateInstance(&Shell,None,CLSCTX_INPROC_SERVER|CLSCTX_LOCAL_SERVER)})?;
    result(unsafe{shell.ToggleDesktop()})
}
pub fn execute_command(command:&str)->Result<(),String>{
    let expanded=expand_environment(command)?;
    let command=expanded.trim();
    if command.is_empty(){return Err("自定义命令为空".into());}
    let (target,args)=if let Some(rest)=command.strip_prefix('"'){
        let (target,args)=rest.split_once('"').ok_or("自定义命令引号没有闭合")?;
        (target,args.trim())
    }else if Path::new(command).exists(){(command,"")}
    else{let end=command.find(char::is_whitespace).unwrap_or(command.len());(&command[..end],command[end..].trim())};
    platform::launch_args(target,(!args.is_empty()).then_some(args),false)
}
static WINDOWS_UPDATES:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn updates_available(settings:&RuntimeSettings)->bool{
    settings.boolean("CheckWinUpdates",true)&&(!remote_session()||settings.boolean("RemoteShutdown",false))&&WINDOWS_UPDATES.load(std::sync::atomic::Ordering::Acquire)
}
pub fn refresh_windows_update_status(){
    WINDOWS_UPDATES.store(windows_update_pending(),std::sync::atomic::Ordering::Release);
}
/// MenuContainer::CheckForUpdates checks Windows Update Agent's read-only
/// SystemInformation COM property, then the optional system notification API.
fn windows_update_pending()->bool{
    use windows::{core::{IUnknown,HRESULT,PCSTR},Win32::{System::{Com::IDispatch_Vtbl,LibraryLoader::*},Foundation::{HMODULE,FreeLibrary}}};
    const CLASS:GUID=GUID::from_u128(0xc01b9ba0_bea7_41ba_b604_d0a36f469133);
    const IID:GUID=GUID::from_u128(0xade87bf7_7b56_4275_8fab_b9b0e591844b);
    #[repr(C)]struct SystemInfo{
        base:IDispatch_Vtbl,
        oem_link:usize,
        reboot_required:unsafe extern "system" fn(*mut std::ffi::c_void,*mut i16)->HRESULT,
    }
    if let Ok(_apartment)=Apartment::new(){
        let object:windows::core::Result<IUnknown>=unsafe{CoCreateInstance(&CLASS,None,CLSCTX_INPROC_SERVER|CLSCTX_LOCAL_SERVER)};
        if let Ok(object)=object{
            let mut raw=std::ptr::null_mut();
            if unsafe{object.query(&IID,&mut raw)}.is_ok()&&!raw.is_null(){
                let info=unsafe{IUnknown::from_raw(raw)};
                // WUAPI.IDL: IDispatch, OemHardwareSupportLink, RebootRequired.
                let vt=unsafe{&**(info.as_raw() as *const *const SystemInfo)};
                let mut reboot=0i16;
                if unsafe{(vt.reboot_required)(info.as_raw(),&mut reboot)}.is_ok()&&reboot!=0{return true;}
            }
        }
    }
    struct Library(HMODULE);
    impl Drop for Library{fn drop(&mut self){let _=unsafe{FreeLibrary(self.0)};}}
    if let Ok(handle)=unsafe{LoadLibraryExW(w!("wuaext.dll"),None,LOAD_LIBRARY_SEARCH_SYSTEM32)}{
        let library=Library(handle);
        if let Some(proc)=unsafe{GetProcAddress(library.0,PCSTR(b"GetAutoUpdateNotification\0".as_ptr()))}{
            let api:unsafe extern "system" fn(u32,*mut u32,*mut u32,*mut u32)->HRESULT=unsafe{std::mem::transmute(proc)};
            let(mut state,mut b,mut c)=(0,0,0);
            if unsafe{api(0,&mut state,&mut b,&mut c)}.is_ok()&&matches!(state,1|2){return true;}
        }
    }
    // Fallback for Windows builds without the above interfaces.
    use windows::Win32::System::Registry::{RegOpenKeyExW,RegCloseKey,HKEY_LOCAL_MACHINE,HKEY,KEY_READ};
    let mut key=HKEY::default();
    let result=unsafe{RegOpenKeyExW(HKEY_LOCAL_MACHINE,windows::core::w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired"),Some(0),KEY_READ,&mut key)};
    if result==windows::Win32::Foundation::ERROR_SUCCESS{let _=unsafe{RegCloseKey(key)};true}else{false}
}
pub fn execute_power(power:ruststart::openshell::commands::PowerCommand,owner:Option<windows::Win32::Foundation::HWND>,settings:&RuntimeSettings)->Result<(),String>{
    use ruststart::openshell::commands::PowerCommand::*;
    match power{
        Lock=>platform::Power::Lock.execute(),Sleep=>platform::Power::Sleep.execute(),
        LogOff=>platform::Power::SignOut.execute(),
        Restart if updates_available(settings)=>shutdown_with_update_policy(true,true),
        Restart=>platform::Power::Restart.execute(),
        Shutdown if updates_available(settings)=>shutdown_with_update_policy(false,true),
        Shutdown=>if settings.boolean("HybridShutdown",true)&&!updates_available(settings){
            let root=std::env::var_os("SystemRoot").ok_or("找不到 Windows 系统目录")?;
            std::process::Command::new(PathBuf::from(root).join("System32/shutdown.exe")).args(["/s","/hybrid","/t","0"]).spawn().map(|_|()).map_err(|e|e.to_string())
        }else{platform::Power::Shutdown.execute()},Hibernate=>platform::hibernate(),
        SwitchUser|Disconnect=>result(unsafe{windows::Win32::System::RemoteDesktop::WTSDisconnectSession(None,u32::MAX,false)}),
        RestartNoUpdate=>shutdown_with_update_policy(true,false),
        ShutdownNoUpdate=>shutdown_with_update_policy(false,false),
        MonitorOff=>{
            use windows::Win32::{Foundation::{WPARAM,LPARAM},UI::WindowsAndMessaging::{DefWindowProcW,WM_SYSCOMMAND,SC_MONITORPOWER}};
            let owner=owner.ok_or("无法取得 RustStart 窗口")?;
            // The default window procedure handles the display power command
            // on our own HWND, rather than broadcasting to taskbar windows.
            let _=unsafe{DefWindowProcW(owner,WM_SYSCOMMAND,WPARAM(SC_MONITORPOWER as usize),LPARAM(2))};
            Ok(())
        },
        ShutdownDialog=>{
            let _apartment=Apartment::new()?;
            let shell:IShellDispatch=result(unsafe{CoCreateInstance(&Shell,None,CLSCTX_INPROC_SERVER|CLSCTX_LOCAL_SERVER)})?;
            result(unsafe{shell.ShutdownWindows()})
        },
    }
}
pub fn search_uri(query:&str)->String{
    let mut uri=String::from("search-ms:query=");
    for b in query.as_bytes(){
        if b.is_ascii_alphanumeric()||b"-._~".contains(b){uri.push(char::from(*b));}
        else{use std::fmt::Write;let _=write!(uri,"%{b:02X}");}
    }
    uri
}
/// Cache the last fully enumerated directory while the user changes only
/// the final path component, matching SearchManager's LastAutoCompletePath.
#[derive(Clone,Default)]
pub struct AutocompleteCache(std::sync::Arc<std::sync::Mutex<Option<(String,std::sync::Arc<Vec<Entry>>)>>>);
impl AutocompleteCache{
    pub fn clear(&self){if let Ok(mut data)=self.0.lock(){*data=None;}}
    pub fn search(&self,path:&str,filter:&str,cancel:&std::sync::atomic::AtomicU64,request:u64)->Result<Vec<Entry>,String>{
        use std::sync::atomic::Ordering;
        let cached=self.0.lock().ok().and_then(|data|data.as_ref().filter(|(directory,_)|directory==path).map(|(_,items)|items.clone()));
        let items=if let Some(items)=cached{items}else{
            let items=std::sync::Arc::new(autocomplete_items(path,cancel,request)?);
            // A superseded enumeration is incomplete and never becomes the
            // directory cache, even if its worker finished after a new query.
            if cancel.load(Ordering::Acquire)!=request{return Ok(Vec::new());}
            if let Ok(mut data)=self.0.lock(){if cancel.load(Ordering::Acquire)==request{*data=Some((path.to_owned(),items.clone()));}}
            items
        };
        Ok(autocomplete_filter(&items,filter,cancel,request))
    }
}
fn autocomplete_filter(items:&[Entry],filter:&str,cancel:&std::sync::atomic::AtomicU64,request:u64)->Vec<Entry>{
    use std::sync::atomic::Ordering;
    #[link(name="shlwapi")]
    unsafe extern "system"{fn PathMatchSpecW(file:*const u16,spec:*const u16)->i32;}
    let pattern=wide(&format!("{filter}*"));
    items.iter().take_while(|_|cancel.load(Ordering::Acquire)==request)
        .filter(|entry|filter.is_empty()||unsafe{PathMatchSpecW(wide(&entry.name).as_ptr(),pattern.as_ptr())}!=0)
        .take(200).cloned().collect()
}
#[cfg(test)]
pub fn autocomplete_search(path:&str,filter:&str,cancel:&std::sync::atomic::AtomicU64,request:u64)->Result<Vec<Entry>,String>{
    AutocompleteCache::default().search(path,filter,cancel,request)
}
fn autocomplete_items(path:&str,cancel:&std::sync::atomic::AtomicU64,request:u64)->Result<Vec<Entry>,String>{
    use std::sync::atomic::Ordering;
    // Shell attribute bits as used by Source CollectSearchItems.
    const FOLDER:u32=0x2000_0000;
    const STREAM:u32=0x0040_0000;
    const LINK:u32=0x0001_0000;
    const HIDDEN:u32=0x0008_0000;
    let _apartment=Apartment::new()?;
    let dir=parse(&expand_environment(path)?)?;
    let attr=result(unsafe{dir.GetAttributes(SFGAO_FLAGS(FOLDER|STREAM|LINK))})?;
    if attr.0 != FOLDER{return Ok(Vec::new());}
    let enumerator:IEnumShellItems=result(unsafe{dir.BindToHandler(None,&BHID_EnumItems)})?;
    let mut entries=Vec::new();
    while cancel.load(Ordering::Acquire)==request{
        let mut row=[None];let mut count=0;
        result(unsafe{enumerator.Next(&mut row,Some(&mut count))})?;
        if count==0{break;}
        let Some(item)=row[0].take()else{continue;};
        let Ok(attrs)=(unsafe{item.GetAttributes(SFGAO_FLAGS(FOLDER|HIDDEN))})else{continue;};
        if attrs.0&HIDDEN!=0{continue;}
        let Some(name)=display(&item,SIGDN_PARENTRELATIVEEDITING).or_else(||display(&item,SIGDN_NORMALDISPLAY))else{continue;};
        let Some(mut target)=display(&item,SIGDN_FILESYSPATH)else{continue;};
        let folder=attrs.0&FOLDER!=0;
        if folder&&!target.ends_with('\\'){target.push('\\');}
        entries.push((folder,Entry::new(name,target,Kind::File)));
    }
    entries.sort_by(|(af,a),(bf,b)|bf.cmp(af).then_with(||compare_names(&a.name,&b.name,true)));
    Ok(entries.into_iter().map(|(_,e)|e).collect())
}
pub fn internet_search(query:&str)->Result<(),String>{
    use std::process::Command;
    use windows::core::HRESULT;
    #[link(name="shlwapi")]
    unsafe extern "system"{fn AssocQueryStringW(flags:u32,kind:u32,assoc:*const u16,extra:*const u16,out:*mut u16,length:*mut u32)->HRESULT;}
    let query=query.trim();
    if query.is_empty()||query.contains('\0'){return Err("搜索关键词为空或无效".into());}
    let mut path=vec![0u16;32768];let mut len=path.len()as u32;
    // ASSOCSTR_EXECUTABLE and current user's http/open association.
    result(unsafe{AssocQueryStringW(0,2,wide("http").as_ptr(),wide("open").as_ptr(),path.as_mut_ptr(),&mut len)}.ok())?;
    let end=path.iter().position(|c|*c==0).unwrap_or(path.len());
    let app=String::from_utf16(&path[..end]).map_err(|e|e.to_string())?;
    if !Path::new(&app).is_absolute(){return Err("找不到默认浏览器的可执行文件".into());}
    // Use Windows' argument quoting instead of concatenating a command line.
    Command::new(app).arg(format!("? {query}")).spawn().map(|_|()).map_err(|e|e.to_string())
}
pub fn indexed_search(query:String,contents:bool,scopes:Vec<ruststart::openshell::search_groups::Scope>,cancel:std::sync::Arc<std::sync::atomic::AtomicU64>,request:u64)->Result<Vec<Entry>,String>{
    use std::sync::atomic::Ordering;
    let _apartment=Apartment::new()?;
    let mut seen=HashSet::new();
    let mut all=Vec::new();
    let mut failure=None;
    let mut succeeded=false;
    // SearchManager queries separate library scopes rather than letting a
    // global top-N result set starve a category. Preserve the global query too.
    for roots in scopes.iter().take(32).map(|s|s.roots.as_slice()).chain(std::iter::once(&[][..])){
        if cancel.load(Ordering::Acquire)!=request{break;}
        match structured_search_folder(&query,contents,roots).and_then(|folder|enumerate_search(&folder,&cancel,request)){
            Ok(entries)=>{
                succeeded=true;
                all.extend(entries.into_iter().filter(|e|seen.insert(e.target.to_lowercase())));
            }
            Err(e)=>{failure=Some(e);}
        }
    }
    if !succeeded&&cancel.load(Ordering::Acquire)==request{if let Some(e)=failure{return Err(e);}}
    Ok(all)
}
fn enumerate_search(folder:&IShellItem,cancel:&std::sync::atomic::AtomicU64,request:u64)->Result<Vec<Entry>,String>{
    use std::sync::atomic::Ordering;
    let e:IEnumShellItems=result(unsafe{folder.BindToHandler(None,&BHID_EnumItems)})?;
    let mut out=Vec::new();
    while out.len()<80 && cancel.load(Ordering::Acquire)==request{
        let mut row=[None];let mut count=0;
        result(unsafe{e.Next(&mut row,Some(&mut count))})?;
        if count==0{break;}
        if let Some(item)=row[0].take(){
            if let (Some(name),Some(target))=(display(&item,SIGDN_NORMALDISPLAY),display(&item,SIGDN_DESKTOPABSOLUTEPARSING)){
                if let Some(path)=display(&item,SIGDN_FILESYSPATH) {
                    out.push(Entry::new(name,path,Kind::File));
                }else if !target.starts_with("search-ms:"){out.push(Entry::new(name,target,Kind::File));}
            }
        }
    }
    Ok(out)
}

fn raw_user_assist_records(key:&str)->Result<HashMap<String,[u8;72]>,String>{
    use windows::Win32::{Foundation::{ERROR_SUCCESS,ERROR_MORE_DATA,ERROR_NO_MORE_ITEMS},System::Registry::*};
    use ruststart::openshell::user_assist::rot13;
    struct Key(HKEY);
    impl Drop for Key{fn drop(&mut self){let _=unsafe{RegCloseKey(self.0)};}}
    let mut handle=HKEY::default();
    let status=unsafe{RegOpenKeyExW(HKEY_CURRENT_USER,PCWSTR(wide(key).as_ptr()),None,KEY_READ,&mut handle)};
    if status!=ERROR_SUCCESS{return Err(format!("UserAssist registry error {}",status.0));}
    let handle=Key(handle);let mut records=HashMap::new();
    for index in 0..100_000u32 {
        let mut name=[0u16;4096];let mut n=name.len()as u32;
        let mut data=[0u8;72];let mut len=data.len()as u32;let mut typ=0;
        let status=unsafe{RegEnumValueW(handle.0,index,Some(PWSTR(name.as_mut_ptr())),&mut n,None,Some(&mut typ),Some(data.as_mut_ptr()),Some(&mut len))};
        if status==ERROR_NO_MORE_ITEMS{break;}
        if status==ERROR_MORE_DATA{continue;}
        if status!=ERROR_SUCCESS{return Err(format!("UserAssist enumeration error {}",status.0));}
        if typ!=REG_BINARY.0||len!=72||n==0||n as usize>name.len(){continue;}
        let identity=rot13(&String::from_utf16_lossy(&name[..n as usize]));
        records.insert(identity,data);
    }
    Ok(records)
}
fn user_assist_records(key:&str)->Result<HashMap<String,ruststart::openshell::user_assist::Usage>,String>{
    Ok(raw_user_assist_records(key)?.into_iter().filter_map(|(id,data)|ruststart::openshell::user_assist::usage(&data).map(|usage|(id,usage))).collect())
}
fn expand_user_assist_path(identity:&str)->String {
    if let Some((guid,suffix))=identity.split_once('}'){
        if let Some(guid)=guid.strip_prefix('{') {
            let hex=guid.replace('-',"");
            if let Ok(id)=u128::from_str_radix(&hex,16) {
                if let Ok(path)=folder_path(&GUID::from_u128(id)){
                    return path.join(suffix.trim_start_matches(['\\','/'])).to_string_lossy().into_owned();
                }
            }
        }
    }
    identity.to_owned()
}
fn file_times(path:&Path)->Option<(u64,u64)>{
    use std::os::windows::{fs::OpenOptionsExt,io::AsRawHandle};
    use windows::Win32::{Storage::FileSystem::*,Foundation::HANDLE};
    let file=fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).share_mode(7).open(path).ok()?;
    let mut info=FILE_BASIC_INFO::default();
    unsafe{GetFileInformationByHandleEx(HANDLE(file.as_raw_handle()),FileBasicInfo,(&mut info as *mut FILE_BASIC_INFO).cast(),std::mem::size_of::<FILE_BASIC_INFO>()as u32)}.ok()?;
    Some((u64::try_from(info.CreationTime).ok()?,u64::try_from(info.ChangeTime).ok()?))
}
fn shortcut_target(path:&Path)->Option<PathBuf>{
    let link:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.ok()?;
    let persist:IPersistFile=link.cast().ok()?;
    let path=wide(&path.to_string_lossy());
    unsafe{persist.Load(PCWSTR(path.as_ptr()),windows::Win32::System::Com::STGM_READ)}.ok()?;
    let pidl=unsafe{link.GetIDList()}.ok()?;
    let item:windows::core::Result<IShellItem>=unsafe{SHCreateItemFromIDList(pidl)};
    unsafe{CoTaskMemFree(Some(pidl.cast()))};
    display(&item.ok()?,SIGDN_FILESYSPATH).map(PathBuf::from)
}
fn install_time()->Option<u64>{
    use windows::Win32::System::Registry::*;
    let mut value=0u32;let mut size=4u32;
    unsafe{RegGetValueW(HKEY_LOCAL_MACHINE,w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),w!("InstallDate"),RRF_RT_REG_DWORD,None,Some((&mut value as *mut u32).cast()),Some(&mut size))}.ok().ok()?;
    if size!=4||value==0{return None;}
    Some(u64::from(value)*10_000_000+ruststart::openshell::new_programs::UNIX_EPOCH)
}
fn new_targets(catalog:&Catalog,settings:&RuntimeSettings)->HashSet<String>{
    use ruststart::openshell::new_programs::{self,Candidate};
    if !settings.boolean("HighlightNew",true){return HashSet::new();}
    let Some(installed)=install_time()else{return HashSet::new();};
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().and_then(|t|u64::try_from(t.as_nanos()/100).ok()).unwrap_or(0)+new_programs::UNIX_EPOCH;
    let base=r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    let Ok(apps)=raw_user_assist_records(&format!("{base}\\{{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}}\\Count"))else{return HashSet::new();};
    let Ok(links)=raw_user_assist_records(&format!("{base}\\{{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}}\\Count"))else{return HashSet::new();};
    let apps:HashMap<_,_>=apps.into_iter().map(|(id,v)|(id.to_lowercase(),v)).collect();
    let links:HashMap<_,_>=links.into_iter().map(|(id,v)|(expand_user_assist_path(&id).to_lowercase(),v)).collect();
    let mut keys=HashSet::new();
    let age=settings.integer("OldProgramsAge",48);
    let mut date=PROPERTYKEY::default();
    let has_date=unsafe{PSGetPropertyKeyFromName(w!("System.DateCreated"),&mut date)}.is_ok();
    let mut exclude=PROPERTYKEY::default();
    let has_exclude=unsafe{PSGetPropertyKeyFromName(w!("System.AppUserModel.ExcludeFromShowInNewInstall"),&mut exclude)}.is_ok();
    for n in &catalog.search {
        if n.folder()||n.item.primary.is_desktop_app{continue;}
        let target=n.target().to_lowercase();let path=Path::new(n.target());
        let packaged=n.item.primary.is_modern;
        let (created,changed,executable)=if packaged{
            if !has_date||!settings.boolean("HighlightNewApps",true){continue;}
            let Some(time)=parse(n.target()).ok().and_then(|i|i.cast::<IShellItem2>().ok()).and_then(|i|unsafe{i.GetFileTime(&date)}.ok())else{continue;};
            ((u64::from(time.dwHighDateTime)<<32)|u64::from(time.dwLowDateTime),None,None)
        }else{
            if !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")){continue;}
            let Some((created,_))=file_times(path)else{continue;};
            if now.checked_sub(created).is_none_or(|v|v/new_programs::HOUR>age.clamp(0,48)as u64){continue;}
            let Some(exe)=shortcut_target(path)else{continue;};
            if !exe.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")){continue;}
            let Some((_,changed))=file_times(&exe)else{continue;};
            (created,Some(changed),Some(exe))
        };
        let excluded=has_exclude&&parse(n.target()).ok().and_then(|i|i.cast::<IShellItem2>().ok()).and_then(|i|unsafe{i.GetBool(&exclude)}.ok()).is_some_and(|v|v.as_bool());
        let used=links.get(&target).is_some_and(|record|new_programs::used(record,created,packaged))
            ||n.appid.as_ref().and_then(|id|apps.get(&id.to_lowercase())).is_some_and(|record|new_programs::used(record,created,packaged))
            ||executable.as_ref().and_then(|path|apps.get(&path.to_string_lossy().to_lowercase())).is_some_and(|record|new_programs::used(record,created,packaged));
        let candidate=Candidate{name:n.name(),created,target_changed:changed,packaged,excluded,used_since_creation:used};
        if new_programs::eligible(candidate,now,installed,age,settings.boolean("HighlightNewApps",true)){keys.insert(target);}
    }
    keys
}
pub fn mark_new(nodes:&mut[Node],keys:&HashSet<String>){
    for node in nodes{
        let matched=node.roots().iter().any(|path|{
            let path=path.to_lowercase();
            keys.contains(&path)||node.folder()&&keys.iter().any(|key|key.starts_with(&format!("{}\\",path.trim_end_matches('\\'))))
        });
        node.item.is_new=matched;
        node.item.primary.is_new=matched;
    }
}
fn frequent(catalog:&Catalog,settings:&RuntimeSettings)->Result<Vec<Node>,String>{
    use ruststart::openshell::user_assist::{order,ignored_link,ignored_executable,Usage};
    let base=r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    let app=user_assist_records(&format!("{base}\\{{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}}\\Count"))?;
    let links=user_assist_records(&format!("{base}\\{{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}}\\Count"))?;
    let app:HashMap<_,_>=app.into_iter().map(|(id,u)|(id.to_lowercase(),u)).collect();
    let links:HashMap<_,_>=links.into_iter().map(|(id,u)|(expand_user_assist_path(&id).to_lowercase(),u)).collect();
    let mut ranked:Vec<(&Node,Usage)>=Vec::new();
    for n in &catalog.search{
        if n.folder()||n.item.primary.is_desktop_app||n.item.primary.is_modern&&!settings.boolean("RecentMetroApps",true)||ignored_link(n.name()){continue;}
        if catalog.pinned.iter().any(|p|p.target().eq_ignore_ascii_case(n.target())||p.appid.as_ref().zip(n.appid.as_ref()).is_some_and(|(a,b)|a.eq_ignore_ascii_case(b))){continue;}
        if !n.item.primary.is_modern && shortcut_target(Path::new(n.target()))
            .is_some_and(|path|ignored_executable(&path.to_string_lossy())) {continue;}
        let link=links.get(&n.target().to_lowercase()).copied();
        let id=n.appid.as_ref().and_then(|id|app.get(&id.to_lowercase()).copied());
        let usage=match (link,id){
            (Some(a),Some(b))=>Usage{rank:a.rank.max(b.rank),timestamp:a.timestamp.max(b.timestamp)},
            (Some(a),None)=>a,(None,Some(b))=>b,(None,None)=>continue,
        };
        let key=n.appid.as_ref().map(|id|format!("APP:{}",id.to_lowercase())).unwrap_or_else(||n.target().to_lowercase());
        if !settings.frequent_visible(&key,usage.timestamp){continue;}
        ranked.push((n,usage));
    }
    ranked.sort_by(|(a,ar),(b,br)|order(*ar,*br).then_with(||a.name().cmp(b.name())));
    let mut seen=HashSet::new();
    Ok(ranked.into_iter().filter_map(|(n,_)|{
        let id=n.appid.as_deref().unwrap_or(n.target()).to_lowercase();
        seen.insert(id).then(||n.clone())
    }).take(settings.integer("MaxRecentPrograms",10).unsigned_abs().min(40)as usize).collect())
}

fn structured_search_folder(query:&str,contents:bool,roots:&[String])->Result<IShellItem,String>{
    use windows::Win32::{Globalization::GetUserDefaultUILanguage,System::Search::{IQueryParserManager,IQueryParser,ICondition,QueryParserManager}};
    let manager:IQueryParserManager=result(unsafe{CoCreateInstance(&QueryParserManager,None,CLSCTX_INPROC_SERVER)})?;
    let language=unsafe{GetUserDefaultUILanguage()};
    let parser:IQueryParser=result(unsafe{manager.CreateLoadedParser(w!("SystemIndex"),language)})?;
    result(unsafe{manager.InitializeOptions(false,true,&parser)})?;
    let query=if contents{query.to_owned()}else{format!("System.FileName:({query})")};
    let solution=result(unsafe{parser.Parse(PCWSTR(wide(&query).as_ptr()),None)})?;
    let mut condition:Option<ICondition>=None;
    result(unsafe{solution.GetQuery(Some(&mut condition),None)})?;
    let condition=condition.ok_or("Windows Search 未返回查询条件")?;
    // CLSID_SearchFolderItemFactory, Windows SDK shobjidl.idl.
    let clsid=GUID::from_u128(0x14010e02_bbbd_41f0_88e3_eda371216584);
    let factory:ISearchFolderItemFactory=result(unsafe{CoCreateInstance(&clsid,None,CLSCTX_INPROC_SERVER)})?;
    result(unsafe{factory.SetCondition(&condition)})?;
    if !roots.is_empty(){
        let scope=search_scope(roots)?;
        result(unsafe{factory.SetScope(&scope)})?;
    }
    // Unscoped query retains the Shell's default current-profile scope.
    result(unsafe{factory.GetShellItem()})
}
fn search_scope(roots:&[String])->Result<IShellItemArray,String>{
        use windows::Win32::UI::Shell::Common::ITEMIDLIST;
        struct Pidls(Vec<*const ITEMIDLIST>);
        impl Drop for Pidls {fn drop(&mut self){for id in &self.0{unsafe{CoTaskMemFree(Some((*id).cast_mut().cast()))};}}}
        let mut ids=Pidls(Vec::new());
        for path in roots.iter().take(64){
            let Ok(item)=parse(path)else{continue;};
            if let Ok(id)=unsafe{SHGetIDListFromObject(&item)}{
                ids.0.push(id.cast_const());
            }
        }
        if ids.0.is_empty(){return Err("Windows Search 库的搜索范围为空".into());}
        result(unsafe{SHCreateShellItemArrayFromIDLists(&ids.0)})
}
pub fn properties(target:&str)->Result<(),String>{
    let _apartment=Apartment::new()?;
    let item=parse(target)?;
    let id=result(unsafe{SHGetIDListFromObject(&item)})?;
    let mut exec=SHELLEXECUTEINFOW{
        cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>()as u32,
        fMask:SEE_MASK_INVOKEIDLIST,lpVerb:w!("properties"),lpIDList:id.cast(),nShow:1,
        ..Default::default()
    };
    let res=result(unsafe{ShellExecuteExW(&mut exec)});
    unsafe{CoTaskMemFree(Some(id.cast()))};
    res
}

/// Ask the real Shell for its complete contextual verbs (including installed
/// Shell extensions). The temporary owner is a RustStart-owned tool window on
/// a separate STA thread: neither Explorer nor the taskbar is subclassed.
pub fn native_context(target:&str)->Result<bool,String>{
    use windows::{core::{PCSTR,PSTR},Win32::{Foundation::{HWND,POINT,WPARAM,LPARAM,LRESULT},System::Com::COINIT_APARTMENTTHREADED,UI::WindowsAndMessaging::*}};
    let hr=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)};
    result(hr.ok())?;
    let _apartment=Apartment(true);
    let item=parse(target)?;
    let menu:IContextMenu=result(unsafe{item.BindToHandler(None,&BHID_SFUIObject)})?;
    struct ContextForwarder {v3:Option<IContextMenu3>,v2:Option<IContextMenu2>}
    unsafe extern "system" fn forward(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,data:usize)->LRESULT{
        // The state remains alive on this same thread until the subclass is
        // removed, including the modal TrackPopupMenuEx dispatch loop.
        let state=unsafe{&*(data as *const ContextForwarder)};
        if matches!(msg,WM_INITMENUPOPUP|WM_DRAWITEM|WM_MEASUREITEM|WM_MENUCHAR){
            if let Some(v3)=&state.v3{
                let mut value=LRESULT(0);
                if unsafe{v3.HandleMenuMsg2(msg,wp,lp,Some(&mut value))}.is_ok(){return value;}
            }else if let Some(v2)=&state.v2{
                if msg!=WM_MENUCHAR&&unsafe{v2.HandleMenuMsg(msg,wp,lp)}.is_ok(){return LRESULT(0);}
            }
        }
        unsafe{DefSubclassProc(hwnd,msg,wp,lp)}
    }
    struct Owner(HWND);
    impl Drop for Owner{fn drop(&mut self){let _=unsafe{DestroyWindow(self.0)};}}
    struct Popup(HMENU);
    impl Drop for Popup{fn drop(&mut self){let _=unsafe{DestroyMenu(self.0)};}}
    let state=ContextForwarder{v3:menu.cast().ok(),v2:menu.cast().ok()};
    let mut cursor=POINT::default();
    result(unsafe{GetCursorPos(&mut cursor)})?;
    let owner=Owner(result(unsafe{CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,
        cursor.x,cursor.y,1,1,None,None,None,None)})?);
    let popup=Popup(result(unsafe{CreatePopupMenu()})?);
    let query=unsafe{menu.QueryContextMenu(popup.0,0,1,0x7fff,CMF_NORMAL)};
    result(query.ok())?;
    // Keep taskbar integration out of this product. Suppress known canonical
    // taskbar modification verbs, never rely on localized labels.
    let mut excluded=HashSet::new();
    let count=(query.0 as u32&0xffff).min(0x7fff);
    for offset in 0..count {
        let mut verb=[0u16;256];
        if unsafe{menu.GetCommandString(offset as usize,GCS_VERBW,None,PSTR(verb.as_mut_ptr().cast()),verb.len()as u32)}.is_ok(){
            let value=String::from_utf16_lossy(&verb[..verb.iter().position(|c|*c==0).unwrap_or(verb.len())]).to_ascii_lowercase();
            if matches!(value.as_str(),"taskbarpin"|"taskbarunpin"|"pintotaskbar"|"unpinfromtaskbar") {
                excluded.insert(offset+1);
                let _=unsafe{DeleteMenu(popup.0,offset+1,MF_BYCOMMAND)};
            }
        }
    }
    let selected;
    if unsafe{SetWindowSubclass(owner.0,Some(forward),1,&state as *const _ as usize)}.as_bool(){
        unsafe{
            let _=ShowWindow(owner.0,SW_SHOWNOACTIVATE);
            let _=SetForegroundWindow(owner.0);
            selected=TrackPopupMenuEx(popup.0,TPM_RETURNCMD.0|TPM_RIGHTBUTTON.0,cursor.x,cursor.y,owner.0,None).0;
            let _=RemoveWindowSubclass(owner.0,Some(forward),1);
        }
    }else{return Err("无法安装 Shell 菜单消息处理器".into());}
    if selected<=0{return Ok(false);}
    if selected>0x7fff||excluded.contains(&(selected as u32)){return Err("Shell 返回无效或排除的菜单命令".into());}
    // Use the numeric command offset returned by this exact IContextMenu.
    let info=CMINVOKECOMMANDINFO{cbSize:std::mem::size_of::<CMINVOKECOMMANDINFO>()as u32,
        hwnd:owner.0,lpVerb:PCSTR((selected-1)as usize as *const u8),nShow:1,..Default::default()};
    result(unsafe{menu.InvokeCommand(&info)})?;
    Ok(true)
}

// MenuCommands.cpp's WindowsUpdateAdjustShutdownFlags: exact queried COM
// interfaces and ABI slots; optional on Windows versions without this service.
// This function is called only after the user confirms a shutdown/restart.
fn adjust_shutdown_flags(flags:u32)->u32{
    use windows::{core::{IUnknown,IUnknown_Vtbl,HRESULT},Win32::System::Registry::*};
    const CLASS:GUID=GUID::from_u128(0xb91d5831_b1bd_4608_8198_d72e155020f7);
    const ORCHESTRATOR:GUID=GUID::from_u128(0x07f3afac_7c8a_4ce7_a5e0_3d24ee8a77e0);
    const MANAGER10:GUID=GUID::from_u128(0x833ee9a0_2999_432c_8ef2_87a8ec2d748d);
    const MANAGER11:GUID=GUID::from_u128(0xb96ba95f_9479_4656_b7a1_6f3a69091910);
    let mut enabled=0u32;let mut size=4u32;
    let status=unsafe{RegGetValueW(HKEY_LOCAL_MACHINE,w!("SOFTWARE\\Microsoft\\WindowsUpdate\\Orchestrator"),w!("EnhancedShutdownEnabled"),RRF_RT_REG_DWORD,None,Some((&mut enabled as *mut u32).cast()),Some(&mut size))};
    if status!=windows::Win32::Foundation::ERROR_SUCCESS{return flags;}
    type Raw=*mut std::ffi::c_void;
    fn query(object:&IUnknown,iid:&GUID)->Option<IUnknown>{
        let mut raw=std::ptr::null_mut();
        if unsafe{object.query(iid,&mut raw)}.is_ok()&&!raw.is_null(){Some(unsafe{IUnknown::from_raw(raw)})}else{None}
    }
    #[repr(C)]struct Orchestrator{
        base:IUnknown_Vtbl,
        before:[usize;3],
        create_manager:unsafe extern "system" fn(Raw,*mut Raw)->HRESULT,
    }
    let Ok(_apartment)=Apartment::new()else{return flags;};
    let object:windows::core::Result<IUnknown>=unsafe{CoCreateInstance(&CLASS,None,CLSCTX_LOCAL_SERVER)};
    let Ok(object)=object else{return flags;};
    let Some(orchestrator)=query(&object,&ORCHESTRATOR)else{return flags;};
    let vt=unsafe{&**(orchestrator.as_raw()as*const*const Orchestrator)};
    let mut raw=std::ptr::null_mut();
    if unsafe{(vt.create_manager)(orchestrator.as_raw(),&mut raw)}.is_err()||raw.is_null(){return flags;}
    let manager=unsafe{IUnknown::from_raw(raw)};
    for (iid,slot) in [(MANAGER10,33usize),(MANAGER11,34usize)]{
        if let Some(manager)=query(&manager,&iid){
            let vtable=unsafe{*(manager.as_raw()as*const*const usize)};
            let function:unsafe extern "system" fn(Raw,u32,*mut u32)->HRESULT=unsafe{std::mem::transmute(*vtable.add(slot))};
            let mut adjusted=flags;
            if unsafe{function(manager.as_raw(),flags,&mut adjusted)}.is_ok(){return adjusted;}
            break;
        }
    }
    flags
}
fn shutdown_request_flags(restart:bool,install_updates:bool)->windows::Win32::System::Shutdown::SHUTDOWN_FLAGS{
    use windows::Win32::System::Shutdown::*;
    let mut flags=if restart{SHUTDOWN_RESTART}else{SHUTDOWN_POWEROFF};
    if install_updates{flags|=SHUTDOWN_INSTALL_UPDATES;}
    flags
}
fn shutdown_with_update_policy(restart:bool,install_updates:bool)->Result<(),String>{
    use windows::Win32::{Foundation::{CloseHandle,GetLastError,HANDLE,LUID,ERROR_NOT_ALL_ASSIGNED},Security::*,System::{Shutdown::*,Threading::{GetCurrentProcess,OpenProcessToken}}};
    // Request the existing token privilege only for this explicit action;
    // Do not request forced closure of other applications; install updates
    // only when selected, then let the update coordinator adjust the flags.
    struct Token(HANDLE);
    impl Drop for Token{fn drop(&mut self){let _=unsafe{CloseHandle(self.0)};}}
    let mut handle=HANDLE::default();
    result(unsafe{OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY|TOKEN_ADJUST_PRIVILEGES,&mut handle)})?;
    let token=Token(handle);
    let mut luid=LUID::default();
    result(unsafe{LookupPrivilegeValueW(None,w!("SeShutdownPrivilege"),&mut luid)})?;
    let enable=TOKEN_PRIVILEGES{PrivilegeCount:1,Privileges:[LUID_AND_ATTRIBUTES{Luid:luid,Attributes:SE_PRIVILEGE_ENABLED}]};
    let mut previous=TOKEN_PRIVILEGES::default();let mut size=0;
    result(unsafe{AdjustTokenPrivileges(token.0,false,Some(&enable),std::mem::size_of::<TOKEN_PRIVILEGES>()as u32,Some(&mut previous),Some(&mut size))})?;
    if unsafe{GetLastError()}==ERROR_NOT_ALL_ASSIGNED{return Err("系统策略未授予关机权限".into());}
    let flags=SHUTDOWN_FLAGS(adjust_shutdown_flags(shutdown_request_flags(restart,install_updates).0));
    let code=unsafe{InitiateShutdownW(None,None,0,flags,SHTDN_REASON_MAJOR_APPLICATION|SHTDN_REASON_FLAG_PLANNED)};
    let _=unsafe{AdjustTokenPrivileges(token.0,false,Some(&previous),0,None,None)};
    if code==0{Ok(())}else{Err(format!("Windows 拒绝关机操作（{code}）"))}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_known_folder_resolves_without_system_modification(){
        let _apartment=Apartment::new().unwrap();
        let folder=folder(&FOLDERID_Programs).unwrap();
        let target=display(&folder,SIGDN_DESKTOPABSOLUTEPARSING).unwrap();
        assert!(!target.trim().is_empty());
        assert!(parse(&target).is_ok());
    }
    #[test]
    fn library_search_scope_preserves_real_directory_identity(){
        let _apartment=Apartment::new().unwrap();
        let root=std::env::temp_dir();
        let scope=search_scope(&[root.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(unsafe{scope.GetCount()}.unwrap(),1);
        let item=unsafe{scope.GetItemAt(0)}.unwrap();
        let actual=PathBuf::from(display(&item,SIGDN_FILESYSPATH).unwrap());
        assert_eq!(actual.canonicalize().unwrap(),root.canonicalize().unwrap());
        assert!(search_scope(&[]).is_err());
    }
    #[test]
    fn update_shutdown_actions_have_distinct_flags_without_executing_power(){
        use windows::Win32::System::Shutdown::*;
        assert_eq!(shutdown_request_flags(false,false),SHUTDOWN_POWEROFF);
        assert_eq!(shutdown_request_flags(true,false),SHUTDOWN_RESTART);
        assert_eq!(shutdown_request_flags(false,true),SHUTDOWN_POWEROFF|SHUTDOWN_INSTALL_UPDATES);
        assert_eq!(shutdown_request_flags(true,true),SHUTDOWN_RESTART|SHUTDOWN_INSTALL_UPDATES);
    }
    #[test]
    fn autocomplete_reuses_completed_folder_until_reset(){
        let dir=std::env::temp_dir().join(format!("RustStart-completion-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        struct Temp(PathBuf);impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _temp=Temp(dir.clone());
        fs::write(dir.join("first.txt"),b"one").unwrap();
        let cache=AutocompleteCache::default();
        let ticket=std::sync::atomic::AtomicU64::new(1);
        let path=dir.to_string_lossy();
        assert_eq!(cache.search(&path,"first",&ticket,1).unwrap().len(),1);
        fs::write(dir.join("second.txt"),b"two").unwrap();
        ticket.store(2,std::sync::atomic::Ordering::Release);
        assert!(cache.search(&path,"second",&ticket,2).unwrap().is_empty());
        cache.clear();
        assert_eq!(cache.search(&path,"second",&ticket,2).unwrap().len(),1);
        assert!(cache.search(&path,"second",&ticket,1).unwrap().is_empty());
    }
    #[test]
    fn dropped_file_copy_and_link_keep_the_source(){
        let dir=std::env::temp_dir().join(format!("RustStart-drop-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        struct Temp(PathBuf);impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _temp=Temp(dir.clone());
        let source=dir.join("示例.txt");fs::write(&source,b"copy test").unwrap();
        let dest=dir.join("destination");fs::create_dir(&dest).unwrap();
        let cancel=std::sync::atomic::AtomicU64::new(1);
        let matching=autocomplete_search(&dir.to_string_lossy(),"示",&cancel,1).unwrap();
        assert_eq!(matching.len(),1);
        // Shell returns the long path even when TEMP uses an 8.3 alias.
        // Compare the actual file identities instead of their spelling.
        assert_eq!(PathBuf::from(&matching[0].target).canonicalize().unwrap(),source.canonicalize().unwrap());
        let folders=autocomplete_search(&dir.to_string_lossy(),"dest",&cancel,1).unwrap();
        assert_eq!(folders.len(),1);
        assert!(folders[0].target.ends_with('\\'));
        drop_files(&[source.clone()],&dest,DropEffect::Copy).unwrap();
        assert_eq!(fs::read(dest.join("示例.txt")).unwrap(),b"copy test");
        drop_files(&[source.clone()],&dest,DropEffect::Link).unwrap();
        assert!(source.is_file()&&dest.join("示例.lnk").is_file());
        {
            let _apartment=Apartment::new().unwrap();
            assert!(native_drag_data(&source.to_string_lossy()).is_ok());
        }
        edit_file(&dest.join("示例.txt").to_string_lossy(),FileEdit::Rename("重命名.txt".into())).unwrap();
        assert!(dest.join("重命名.txt").is_file());
        assert!(!dest.join("示例.txt").exists());
        create_menu_item(&dest,"新建目录",None).unwrap();
        assert!(dest.join("新建目录").is_dir());
        assert!(create_menu_item(&dest,"新建目录",None).is_err());
        assert!(create_menu_item(&dest,"..",None).is_err());
        create_menu_item(&dest,"新建链接",Some(&source.to_string_lossy())).unwrap();
        assert!(dest.join("新建链接.lnk").is_file());
        assert!(create_menu_item(&dest,"新建链接",Some(&source.to_string_lossy())).is_err());
    }
    #[test]
    fn real_shell_shortcut_round_trip_in_isolated_temporary_directory(){
        let _apartment=Apartment::new().unwrap();
        let directory=std::env::temp_dir().join(format!("RustStart-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&directory).unwrap();
        struct Temp(PathBuf);
        impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _temp=Temp(directory.clone());
        let target=directory.join("Launcher target 中文.txt");
        fs::write(&target,b"RustStart Windows Shell test").unwrap();
        let shortcut=directory.join("快捷方式.lnk");
        create_shortcut(&target.to_string_lossy(),&shortcut).unwrap();
        assert!(shortcut.is_file());
        let link:IShellLinkW=unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)}.unwrap();
        let persist:IPersistFile=link.cast().unwrap();
        let name=wide(&shortcut.to_string_lossy());
        unsafe{persist.Load(PCWSTR(name.as_ptr()),windows::Win32::System::Com::STGM_READ)}.unwrap();
        let pidl=unsafe{link.GetIDList()}.unwrap();
        let item:IShellItem=unsafe{SHCreateItemFromIDList(pidl)}.unwrap();
        unsafe{CoTaskMemFree(Some(pidl.cast()))};
        let actual=PathBuf::from(display(&item,SIGDN_FILESYSPATH).unwrap());
        assert_eq!(actual.canonicalize().unwrap(),target.canonicalize().unwrap());
    }
}
