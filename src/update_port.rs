//! Bounded HTTPS metadata and explicit user-requested package staging via WinHTTP.
use std::{ffi::c_void,ptr};
use crate::shell_port::wide;
use ruststart::openshell::update::{self,Available};
type Internet=*mut c_void;
#[link(name="winhttp")]
unsafe extern "system"{
    fn WinHttpOpen(agent:*const u16,access:u32,proxy:*const u16,bypass:*const u16,flags:u32)->Internet;
    fn WinHttpConnect(session:Internet,server:*const u16,port:u16,reserved:u32)->Internet;
    fn WinHttpOpenRequest(connection:Internet,verb:*const u16,path:*const u16,version:*const u16,referer:*const u16,accept:*const *const u16,flags:u32)->Internet;
    fn WinHttpSetTimeouts(handle:Internet,resolve:i32,connect:i32,send:i32,receive:i32)->i32;
    fn WinHttpSendRequest(request:Internet,headers:*const u16,length:u32,optional:*mut c_void,optional_len:u32,total:u32,context:usize)->i32;
    fn WinHttpReceiveResponse(request:Internet,reserved:*mut c_void)->i32;
    fn WinHttpQueryHeaders(request:Internet,level:u32,name:*const u16,buffer:*mut c_void,length:*mut u32,index:*mut u32)->i32;
    fn WinHttpReadData(request:Internet,buffer:*mut c_void,length:u32,read:*mut u32)->i32;
    fn WinHttpCloseHandle(handle:Internet)->i32;
    fn WinHttpSetOption(handle:Internet,option:u32,buffer:*const c_void,length:u32)->i32;
}
struct Handle(Internet);
impl Handle{fn new(raw:Internet)->Result<Self,String>{if raw.is_null(){Err(std::io::Error::last_os_error().to_string())}else{Ok(Self(raw))}}}
impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0)};}}
fn check(ok:i32)->Result<(),String>{if ok==0{Err(std::io::Error::last_os_error().to_string())}else{Ok(())}}
fn request(host:&str,path:&str,max:usize,json:bool)->Result<Option<Vec<u8>>,String>{
    // Default OS proxy settings, TLS validation left fully enabled.
    let session=Handle::new(unsafe{WinHttpOpen(wide(concat!("RustStart/",env!("CARGO_PKG_VERSION"))).as_ptr(),4,ptr::null(),ptr::null(),0)})?;
    check(unsafe{WinHttpSetTimeouts(session.0,4000,4000,4000,4000)})?;
    let connection=Handle::new(unsafe{WinHttpConnect(session.0,wide(host).as_ptr(),443,0)})?;
    let request=Handle::new(unsafe{WinHttpOpenRequest(connection.0,wide("GET").as_ptr(),wide(path).as_ptr(),ptr::null(),ptr::null(),ptr::null(),0x00800000)})?;
    // Never follow an HTTPS redirect to HTTP (WinHTTP redirect policy 1).
    let policy=1u32;
    check(unsafe{WinHttpSetOption(request.0,88,(&policy as *const u32).cast(),4)})?;
    let headers=wide(if json{"Accept: application/vnd.github+json\r\n"}else{"Accept: application/octet-stream\r\n"});
    check(unsafe{WinHttpSendRequest(request.0,headers.as_ptr(),u32::MAX,ptr::null_mut(),0,0,0)})?;
    check(unsafe{WinHttpReceiveResponse(request.0,ptr::null_mut())})?;
    let mut status=0u32;let mut size=4u32;
    check(unsafe{WinHttpQueryHeaders(request.0,19|0x20000000,ptr::null(),(&mut status as *mut u32).cast(),&mut size,ptr::null_mut())})?;
    if status==404{return Ok(None);}
    if status!=200{return Err(format!("GitHub Release API HTTP {status}"));}
    let mut body=Vec::new();
    let mut buffer=[0u8;4096];
    loop{
        let mut read=0u32;
        check(unsafe{WinHttpReadData(request.0,buffer.as_mut_ptr().cast(),buffer.len() as u32,&mut read)})?;
        if read==0{break;}
        if body.len()+read as usize>max{return Err("更新数据超出大小限制".into());}
        body.extend_from_slice(&buffer[..read as usize]);
    }
    Ok(Some(body))
}

pub fn latest()->Result<Option<Available>,String>{
    let Some(body)=request("api.github.com","/repos/YuukiRitoTeng/RustStart/releases/latest",256*1024,true)?else{return Ok(None)};
    update::available(std::str::from_utf8(&body).map_err(|e|e.to_string())?,env!("CARGO_PKG_VERSION"))
}
/// The per-user installer is already ownership checked, hash verified and
/// rollback capable. Reuse the installed trusted script rather than downloading
/// executable installer code. Portable copies use the manual release page.
pub fn installable_here()->bool{
    installed_root().is_ok()
}
fn installed_root()->Result<std::path::PathBuf,String>{
    let root=std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("找不到 LocalAppData")?).join("Programs").join("RustStart");
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    if !exe.to_string_lossy().eq_ignore_ascii_case(&root.join("ruststart.exe").to_string_lossy()){return Err("便携版本请从正式发布页手动更新".into());}
    if std::fs::read_to_string(root.join(".ruststart-install")).map_err(|e|e.to_string())?.trim_start_matches('\u{feff}').trim()!="RustStart.OpenShellPort.v1"||!root.join("install.ps1").is_file(){return Err("找不到已安装版本的安装标识".into());}
    Ok(root)
}
fn sha256(data:&[u8])->Result<String,String>{
    type Algorithm=*mut c_void;
    #[link(name="bcrypt")]
    unsafe extern "system"{
        fn BCryptOpenAlgorithmProvider(algorithm:*mut Algorithm,id:*const u16,implementation:*const u16,flags:u32)->i32;
        fn BCryptHash(algorithm:Algorithm,secret:*mut u8,secret_len:u32,input:*const u8,input_len:u32,output:*mut u8,output_len:u32)->i32;
        fn BCryptCloseAlgorithmProvider(algorithm:Algorithm,flags:u32)->i32;
    }
    struct Provider(Algorithm);
    impl Drop for Provider{fn drop(&mut self){unsafe{BCryptCloseAlgorithmProvider(self.0,0)};}}
    let mut handle=ptr::null_mut();let name=wide("SHA256");
    let status=unsafe{BCryptOpenAlgorithmProvider(&mut handle,name.as_ptr(),ptr::null(),0)};
    if status<0{return Err(format!("无法初始化 SHA-256（{status:#x}）"));}
    let provider=Provider(handle);
    let mut digest=[0u8;32];let len=u32::try_from(data.len()).map_err(|_|"更新文件太大")?;
    let status=unsafe{BCryptHash(provider.0,ptr::null_mut(),0,data.as_ptr(),len,digest.as_mut_ptr(),32)};
    if status<0{return Err(format!("SHA-256 计算失败（{status:#x}）"));}
    Ok(digest.iter().map(|b|format!("{b:02x}")).collect())
}
#[test]fn windows_sha256_known_vector(){
    assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
pub fn install(available:Available)->Result<(),String>{
    use std::{fs,io::Write,time::{SystemTime,UNIX_EPOCH}};
    let root=installed_root()?;
    if !available.installable||update::version(&available.tag).is_none(){return Err("正式版本没有完整安装资源".into());}
    // Refresh metadata before acting; do not download a stale selection.
    if latest()?.as_ref()!=Some(&available){return Err("版本已变更，请重新检查更新".into());}
    let prefix=format!("/YuukiRitoTeng/RustStart/releases/download/{}/",available.tag);
    let digest=request("github.com",&format!("{prefix}ruststart.exe.sha256"),4096,false)?.ok_or("缺少完整性校验文件")?;
    let expected=std::str::from_utf8(&digest).map_err(|e|e.to_string())?.split_whitespace().next().ok_or("缺少 SHA-256")?;
    if expected.len()!=64||!expected.bytes().all(|b|b.is_ascii_hexdigit()){return Err("无效的 SHA-256 校验值".into());}
    let binary=request("github.com",&format!("{prefix}ruststart.exe"),128*1024*1024,false)?.ok_or("找不到更新程序")?;
    if !binary.starts_with(b"MZ"){return Err("下载结果不是 Windows 可执行文件".into());}
    if !sha256(&binary)?.eq_ignore_ascii_case(expected){return Err("更新文件 SHA-256 校验失败，未启动安装程序".into());}
    let id=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e|e.to_string())?.as_millis();
    // Exclusive, non-reused directory. Do not write to the installed binary.
    let stage=root.join(format!("update-{}-{id}",std::process::id()));
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let result=(||{
        for (name,bytes) in [("ruststart.exe",binary.as_slice()),("ruststart.exe.sha256",digest.as_slice())]{
            fs::OpenOptions::new().write(true).create_new(true).open(stage.join(name)).and_then(|mut f|{f.write_all(bytes)?;f.sync_all()}).map_err(|e|e.to_string())?;
        }
        fs::copy(root.join("install.ps1"),stage.join("install.ps1")).map_err(|e|e.to_string())?;
        let system=std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?;
        let powershell=std::path::PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        std::process::Command::new(powershell).args(["-NoProfile","-File"]).arg(stage.join("install.ps1")).arg("-NoAutostart").spawn().map(|_|()).map_err(|e|e.to_string())
    })();
    if result.is_err(){for name in ["ruststart.exe","ruststart.exe.sha256","install.ps1"]{let _=fs::remove_file(stage.join(name));}let _=fs::remove_dir(&stage);}
    result
}
