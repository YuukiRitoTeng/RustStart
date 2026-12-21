//! Small Windows Shell adapter. COM objects and GDI handles never leave the discovery worker.
use ruststart::{config_dir, sort_entries, Entry, Kind};
use std::{ffi::c_void, fs, hash::{Hash, Hasher}, path::{Path, PathBuf}, ptr, process::Command};

type HResult = i32;
type Handle = *mut c_void;
#[repr(C)]
struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid { Guid { a,b,c,d } }
const SHELL_ITEM: Guid = guid(0x43826d1e,0xe718,0x42ee,[0xbc,0x55,0xa1,0xe2,0x61,0xc3,0x7b,0xfe]);
const ENUM_ITEMS: Guid = guid(0x70629033,0xe363,0x4a28,[0xa5,0x67,0x0d,0xb7,0x80,0x06,0xe6,0xd7]);
const BHID_ENUM_ITEMS: Guid = guid(0x94f60519,0x2850,0x4924,[0xaa,0x5a,0xd1,0x5e,0x84,0x86,0x80,0x39]);
const IMAGE_FACTORY: Guid = guid(0xbcc18b79,0xba16,0x442f,[0x80,0xc4,0x8a,0x59,0xc3,0x0c,0x46,0x3b]);
#[repr(C)]
struct Size { cx: i32, cy: i32 }
#[repr(C)]
struct Bitmap { kind: i32, width: i32, height: i32, width_bytes: i32, planes: u16, bits_pixel: u16, bits: Handle }
#[repr(C)]
struct BitmapInfo { size: u32, width: i32, height: i32, planes: u16, bit_count: u16, compression: u32, size_image: u32, xppm: i32, yppm: i32, clr_used: u32, clr_important: u32, colors: [u32; 1] }

#[link(name="ole32")]
unsafe extern "system" { fn CoInitializeEx(reserved: Handle, mode: u32) -> HResult; fn CoUninitialize(); fn CoTaskMemFree(value: Handle); }
#[link(name="shell32")]
unsafe extern "system" { fn SHCreateItemFromParsingName(path: *const u16, bind: Handle, iid: *const Guid, out: *mut Handle) -> HResult; fn ExtractIconExW(path:*const u16,index:i32,large:*mut Handle,small:*mut Handle,count:u32)->u32; fn ShellExecuteW(hwnd: Handle, verb: *const u16, path: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize; }
#[link(name="gdi32")]
unsafe extern "system" { fn GetObjectW(obj: Handle, size: i32, out: Handle) -> i32; fn GetDIBits(dc: Handle, bitmap: Handle, start: u32, count: u32, bits: Handle, info: *mut BitmapInfo, usage: u32) -> i32; fn DeleteObject(obj: Handle) -> i32;
    fn CreateCompatibleDC(dc:Handle)->Handle;
    fn DeleteDC(dc:Handle)->i32;
    fn CreateDIBSection(dc:Handle,info:*const BitmapInfo,usage:u32,bits:*mut Handle,section:Handle,offset:u32)->Handle;
    fn SelectObject(dc:Handle,obj:Handle)->Handle;
    fn GdiFlush()->i32;
}
#[link(name="user32")]
unsafe extern "system" { fn GetDC(hwnd: Handle) -> Handle; fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32; fn LockWorkStation() -> i32;
    fn DrawIconEx(dc:Handle,x:i32,y:i32,icon:Handle,cx:i32,cy:i32,step:u32,brush:Handle,flags:u32)->i32;
    fn DestroyIcon(icon:Handle)->i32;
}
#[link(name="PowrProf")]
unsafe extern "system" { fn SetSuspendState(hibernate: u8, force: u8, disable_wake: u8) -> u8; }

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
fn error(hr: HResult) -> String { format!("Windows Shell HRESULT 0x{:08X}", hr as u32) }
struct Apartment;
impl Apartment { fn new() -> Result<Self, String> { let h = unsafe { CoInitializeEx(ptr::null_mut(), 2) }; if h < 0 { Err(error(h)) } else { Ok(Self) } } }
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize() } } }
struct Com(Handle);
impl Com {
    fn checked(hr: HResult, p: Handle) -> Result<Self, String> { if hr < 0 || p.is_null() { Err(error(hr)) } else { Ok(Self(p)) } }
    // COM ABI: every interface begins with a pointer to its vtable. Callers supply the documented method index/signature.
    unsafe fn method(&self, slot: usize) -> Handle { unsafe { *(*(self.0 as *const *const Handle)).add(slot) } }
    fn parse(target: &str) -> Result<Self, String> { let mut p = ptr::null_mut(); let hr = unsafe { SHCreateItemFromParsingName(wide(target).as_ptr(), ptr::null_mut(), &SHELL_ITEM, &mut p) }; Self::checked(hr, p) }
    fn name(&self, kind: u32) -> Option<String> {
        let f: unsafe extern "system" fn(Handle, u32, *mut *mut u16) -> HResult = unsafe { std::mem::transmute(self.method(5)) };
        let mut p = ptr::null_mut(); let hr = unsafe { f(self.0, kind, &mut p) }; if hr < 0 || p.is_null() { return None; }
        let mut n = 0; unsafe { while *p.add(n) != 0 { n += 1; } }
        let value = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(p, n)) }; unsafe { CoTaskMemFree(p.cast()) }; Some(value)
    }
    fn enumerate(&self) -> Result<Self, String> {
        let f: unsafe extern "system" fn(Handle, Handle, *const Guid, *const Guid, *mut Handle) -> HResult = unsafe { std::mem::transmute(self.method(3)) };
        let mut p = ptr::null_mut(); let hr = unsafe { f(self.0, ptr::null_mut(), &BHID_ENUM_ITEMS, &ENUM_ITEMS, &mut p) }; Self::checked(hr,p)
    }
    fn next(&self) -> Result<Option<Self>, String> {
        let f: unsafe extern "system" fn(Handle, u32, *mut Handle, *mut u32) -> HResult = unsafe { std::mem::transmute(self.method(3)) };
        let mut p = ptr::null_mut(); let mut fetched = 0; let hr = unsafe { f(self.0, 1, &mut p, &mut fetched) };
        if hr < 0 { return Err(error(hr)); } if fetched == 0 { return Ok(None); } Self::checked(hr,p).map(Some)
    }
    fn query(&self, iid: &Guid) -> Result<Self, String> {
        let f: unsafe extern "system" fn(Handle, *const Guid, *mut Handle) -> HResult = unsafe { std::mem::transmute(self.method(0)) };
        let mut p = ptr::null_mut(); let hr = unsafe { f(self.0, iid, &mut p) }; Self::checked(hr,p)
    }
}
impl Drop for Com { fn drop(&mut self) { let release: unsafe extern "system" fn(Handle) -> u32 = unsafe { std::mem::transmute(self.method(2)) }; unsafe { release(self.0); } } }
struct GdiBitmap(Handle);
impl Drop for GdiBitmap { fn drop(&mut self) { unsafe { DeleteObject(self.0); } } }
fn icon_path(target:&str)->Option<PathBuf>{
    let dir=config_dir().ok()?.join("icons-v1");
    let mut hash=std::collections::hash_map::DefaultHasher::new();target.hash(&mut hash);
    Some(dir.join(format!("{:016x}.png",hash.finish())))
}
pub(crate) fn cached_icon(target:&str)->Option<PathBuf>{icon_path(target).filter(|p|p.is_file())}
fn save_icon(path:&Path,pixels:&[u8],width:u32,height:u32)->Option<PathBuf>{
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    fs::create_dir_all(path.parent()?).ok()?;
    let tmp=path.with_extension(format!("{}.{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let saved=image::save_buffer_with_format(&tmp,pixels,width,height,image::ColorType::Rgba8,image::ImageFormat::Png).ok().is_some();
    if saved{let _=fs::rename(&tmp,path);}
    let _=fs::remove_file(&tmp);
    path.is_file().then(||path.to_owned())
}
fn icon(item: &Com, target: &str) -> Option<PathBuf> {
    let path=icon_path(target)?;if path.is_file(){return Some(path);}
    let factory = item.query(&IMAGE_FACTORY).ok()?;
    let get: unsafe extern "system" fn(Handle, Size, u32, *mut Handle) -> HResult = unsafe { std::mem::transmute(factory.method(3)) };
    let mut bitmap = ptr::null_mut(); let hr = unsafe { get(factory.0, Size {cx: 48, cy: 48}, 4, &mut bitmap) }; if hr < 0 || bitmap.is_null() { return None; }
    let bmp = GdiBitmap(bitmap);
    let mut obj: Bitmap = unsafe { std::mem::zeroed() };
    if unsafe { GetObjectW(bmp.0, std::mem::size_of::<Bitmap>() as i32, (&mut obj as *mut Bitmap).cast()) } == 0 { return None; }
    let w = obj.width; let h = obj.height; if w <= 0 || h <= 0 || w > 512 || h > 512 { return None; }
    let mut info = BitmapInfo { size: 40, width: w, height: -h, planes: 1, bit_count: 32, compression: 0, size_image: 0, xppm: 0,yppm: 0,clr_used: 0,clr_important: 0,colors: [0] };
    let mut pixels = vec![0u8; (w * h * 4) as usize]; let dc = unsafe { GetDC(ptr::null_mut()) }; if dc.is_null() { return None; }
    let rows = unsafe { GetDIBits(dc, bmp.0, 0, h as u32, pixels.as_mut_ptr().cast(), &mut info, 0) }; unsafe { ReleaseDC(ptr::null_mut(),dc); }
    if rows != h { return None; }
    let all_zero = pixels.chunks_exact(4).all(|p| p[3] == 0);
    for p in pixels.chunks_exact_mut(4) { p.swap(0,2); if all_zero { p[3] = 255; } else if p[3] != 0 && p[3] != 255 { let a = p[3] as u32; for c in &mut p[..3] { *c = ((*c as u32 * 255 / a).min(255)) as u8; } } }
    save_icon(&path,&pixels,w as u32,h as u32)
}
fn shell_apps() -> Result<Vec<Entry>, String> {
    let _apartment = Apartment::new()?;
    let folder = Com::parse("shell:AppsFolder").or_else(|_| Com::parse("::{4234d49b-0245-4df3-b780-3893943456e1}"))?;
    let enumerator = folder.enumerate()?; let mut result = Vec::new();
    while let Some(item) = enumerator.next()? {
        if let (Some(name), Some(target)) = (item.name(0), item.name(0x80028000)) {
            if name.is_empty() || target.is_empty() { continue; }
            let mut entry = Entry::new(name, target, Kind::App); entry.icon = icon(&item, &entry.target); result.push(entry);
        }
    }
    if result.is_empty() { return Err("AppsFolder did not return applications".into()); }
    sort_entries(&mut result); Ok(result)
}
fn scan(root: &Path, depth: usize, limit: usize, out: &mut Vec<Entry>, kind: Kind, only_links: bool) {
    if depth == 0 || out.len() >= limit { return; }
    let Ok(children) = fs::read_dir(root) else { return; };
    for item in children.flatten() {
        if out.len() >= limit { break; }
        let Ok(ty) = item.file_type() else { continue; }; let path = item.path();
        if ty.is_symlink() { continue; }
        if ty.is_dir() { scan(&path, depth-1, limit,out,kind,only_links); continue; }
        if !ty.is_file() { continue; }
        if only_links && !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("lnk")) { continue; }
        let name = if only_links { path.file_stem() } else { path.file_name() };
        if let Some(name) = name { let name = name.to_string_lossy().into_owned(); if name != "desktop.ini" { out.push(Entry::new(name, path.to_string_lossy(), kind)); } }
    }
}
pub fn discover() -> (Vec<Entry>, Option<String>) {
    let (mut result, warning) = match shell_apps() { Ok(apps) => (apps,None), Err(e) => {
        let mut apps = Vec::new(); for var in ["APPDATA","PROGRAMDATA"] { if let Some(root) = std::env::var_os(var) { scan(&PathBuf::from(root).join("Microsoft/Windows/Start Menu/Programs"), 12, 20000, &mut apps, Kind::App, true); } }
        (apps, Some(format!("应用目录获取失败，已回退到快捷方式：{e}")))
    } };
    for (name, target) in [("设置", "ms-settings:"), ("显示设置", "ms-settings:display"), ("蓝牙和设备", "ms-settings:bluetooth"), ("个性化", "ms-settings:personalization"), ("Windows 更新", "ms-settings:windowsupdate"), ("网络和 Internet", "ms-settings:network"), ("已安装应用", "ms-settings:appsfeatures"), ("系统信息", "ms-settings:about"), ("声音", "ms-settings:sound"), ("电源和电池", "ms-settings:powersleep")] { result.push(Entry::new(name,target,Kind::Setting)); }
    sort_entries(&mut result); (result,warning)
}
pub fn discover_files() -> Vec<Entry> {
    let mut result = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE") { let home = PathBuf::from(home); for folder in ["Desktop","Documents","Downloads","Pictures","Music","Videos"] { scan(&home.join(folder), 10, 25000, &mut result, Kind::File, false); } }
    sort_entries(&mut result); result
}

pub fn launch(target: &str, admin: bool) -> Result<(),String> {
    if target.contains('\0') { return Err("无效的目标路径".into()); }
    let verb = wide(if admin { "runas" } else { "open" }); let target = wide(target);
    let rc = unsafe { ShellExecuteW(ptr::null_mut(), verb.as_ptr(), target.as_ptr(), ptr::null(), ptr::null(), 1) };
    if rc <= 32 { Err(format!("Windows 无法打开该项目（代码 {rc}）")) } else { Ok(()) }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power { Lock, Sleep, SignOut, Restart, Shutdown }
impl Power {
    pub fn label(self) -> &'static str { match self { Self::Lock=>"锁定",Self::Sleep=>"睡眠",Self::SignOut=>"注销",Self::Restart=>"重启",Self::Shutdown=>"关机" } }
    pub fn execute(self) -> Result<(),String> {
        match self {
            Self::Lock => if unsafe { LockWorkStation() } != 0 { Ok(()) } else { Err("无法锁定工作站".into()) },
            Self::Sleep => if unsafe { SetSuspendState(0,0,0) } != 0 { Ok(()) } else { Err("当前电源策略不允许睡眠".into()) },
            other => { let root = std::env::var_os("SystemRoot").ok_or("找不到 Windows 系统目录")?; let app = PathBuf::from(root).join("System32/shutdown.exe"); let args: &[&str] = match other { Self::SignOut => &["/l"], Self::Restart => &["/r","/t","0"], Self::Shutdown => &["/s","/t","0"], _ => unreachable!() }; Command::new(app).args(args).spawn().map(|_|()).map_err(|e| e.to_string()) }
        }
    }
}

/// Open-Shell's custom icon path uses a final comma followed by a resource
/// ID (negative index for the Shell API). Load bare DLL names from System32,
/// never from the current working directory.
pub(crate) fn custom_icon(location:&str)->Option<PathBuf>{
    if location.eq_ignore_ascii_case("none"){return None;}
    let expanded=crate::shell_port::expand_environment(location).ok()?;
    let (file,index)=expanded.rsplit_once(',').and_then(|(path,id)|id.trim().parse::<i32>().ok().and_then(|id|id.checked_neg().map(|i|(path,i)))).unwrap_or((expanded.as_str(),0));
    let file=file.trim().trim_matches('"');
    if file.is_empty(){return icon_for_target("shell:AppsFolder");}
    let raw=PathBuf::from(file);
    let path=if raw.is_absolute(){raw}else{
        if raw.components().count()!=1{return None;}
        PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join(raw)
    };
    if !path.is_file(){return None;}
    if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("png")){return Some(path);}
    let key=format!("custom-icon:{}:{index}",path.display());
    let output=icon_path(&key)?;
    if output.is_file(){return Some(output);}
    // HICON and GDI bitmap remain owned by this worker for the whole conversion.
    let mut handle=ptr::null_mut();
    if unsafe{ExtractIconExW(wide(&path.to_string_lossy()).as_ptr(),index,&mut handle,ptr::null_mut(),1)}!=1||handle.is_null(){return None;}
    struct Icon(Handle);impl Drop for Icon{fn drop(&mut self){unsafe{DestroyIcon(self.0)};}}
    struct Dc(Handle);impl Drop for Dc{fn drop(&mut self){unsafe{DeleteDC(self.0)};}}
    let icon=Icon(handle);let dc=Dc(unsafe{CreateCompatibleDC(ptr::null_mut())});
    if dc.0.is_null(){return None;}
    let info=BitmapInfo{size:40,width:48,height:-48,planes:1,bit_count:32,compression:0,size_image:0,xppm:0,yppm:0,clr_used:0,clr_important:0,colors:[0]};
    let mut bits=ptr::null_mut();
    let bitmap=GdiBitmap(unsafe{CreateDIBSection(dc.0,&info,0,&mut bits,ptr::null_mut(),0)});
    if bitmap.0.is_null()||bits.is_null(){return None;}
    let old=unsafe{SelectObject(dc.0,bitmap.0)};
    if old.is_null()||old as isize == -1{return None;}
    let result=(||{
        // SAFETY: CreateDIBSection created exactly this bounded 48x48 BGRA buffer,
        // which stays selected into this private DC until conversion finishes.
        let pixels=unsafe{std::slice::from_raw_parts_mut(bits.cast::<u8>(),48*48*4)};
        pixels.fill(0);
        if unsafe{DrawIconEx(dc.0,0,0,icon.0,48,48,0,ptr::null_mut(),3)}==0{return None;}
        unsafe{GdiFlush();}
        let mut rgba=pixels.to_vec();
        if rgba.chunks_exact(4).all(|p|p[3]==0){
            // Legacy AND/XOR masks: derive alpha by comparing black and white
            // backdrops instead of treating all black pixels as transparent.
            pixels.fill(255);
            if unsafe{DrawIconEx(dc.0,0,0,icon.0,48,48,0,ptr::null_mut(),3)}==0{return None;}
            unsafe{GdiFlush();}
            for (black,white) in rgba.chunks_exact_mut(4).zip(pixels.chunks_exact(4)){
                let difference=white[..3].iter().zip(&black[..3]).map(|(w,b)|w.saturating_sub(*b)as u16).sum::<u16>()/3;
                black[3]=(255-difference)as u8;
            }
        }
        for p in rgba.chunks_exact_mut(4){p.swap(0,2);if p[3]>0&&p[3]<255{let a=p[3]as u32;for c in &mut p[..3]{*c=((*c as u32*255/a).min(255))as u8;}}}
        save_icon(&output,&rgba,48,48)
    })();
    unsafe{SelectObject(dc.0,old);}
    result
}
/// Colorize only a grayscale modern-app icon, keeping its original alpha
/// and leaving the ordinary cached PNG untouched (ItemManager.cpp).
pub(crate) fn monochrome_icon(path:&Path)->Option<PathBuf>{
    let mut picture=image::open(path).ok()?.into_rgba8();
    if picture.pixels().any(|p|p[3]>12&&(p[0].abs_diff(p[1])>8||p[1].abs_diff(p[2])>8)){return None;}
    let color=unsafe{windows::Win32::Graphics::Gdi::GetSysColor(windows::Win32::Graphics::Gdi::COLOR_HIGHLIGHT)};
    let rgb=[color as u8,(color>>8) as u8,(color>>16) as u8];
    let variant=path.with_file_name(format!("{}-mono-{color:06x}.png",path.file_stem()?.to_string_lossy()));
    if variant.is_file(){return Some(variant);}
    for p in picture.pixels_mut(){p[0]=rgb[0];p[1]=rgb[1];p[2]=rgb[2];}
    save_icon(&variant,picture.as_raw(),picture.width(),picture.height())
}
pub(crate) fn icon_for_target(target:&str)->Option<PathBuf> {
    if let Some(path)=cached_icon(target){return Some(path);}
    let _apartment=Apartment::new().ok()?;
    let item=Com::parse(target).ok()?;
    icon(&item,target)
}

pub(crate) fn launch_args(target:&str,args:Option<&str>,admin:bool)->Result<(),String>{
    if target.contains('\0')||args.is_some_and(|s|s.contains('\0')){return Err("无效的启动目标".into());}
    let target=wide(target);let verb=wide(if admin{"runas"}else{"open"});let args=args.map(wide);
    let rc=unsafe{ShellExecuteW(ptr::null_mut(),verb.as_ptr(),target.as_ptr(),args.as_ref().map_or(ptr::null(),|v|v.as_ptr()),ptr::null(),1)};
    if rc<=32{Err(format!("Windows 无法打开该项目（代码 {rc}）"))}else{Ok(())}
}
pub(crate) fn hibernate()->Result<(),String>{
    if unsafe{SetSuspendState(1,0,0)}!=0{Ok(())}else{Err("系统不支持休眠或当前电源策略不允许".into())}
}
