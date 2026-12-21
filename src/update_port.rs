//! Bounded, read-only HTTPS update metadata request using Windows WinHTTP.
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
}
struct Handle(Internet);
impl Handle{fn new(raw:Internet)->Result<Self,String>{if raw.is_null(){Err(std::io::Error::last_os_error().to_string())}else{Ok(Self(raw))}}}
impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0)};}}
fn check(ok:i32)->Result<(),String>{if ok==0{Err(std::io::Error::last_os_error().to_string())}else{Ok(())}}
pub fn latest()->Result<Option<Available>,String>{
    // Default OS proxy settings, TLS validation left fully enabled.
    let session=Handle::new(unsafe{WinHttpOpen(wide(concat!("RustStart/",env!("CARGO_PKG_VERSION"))).as_ptr(),4,ptr::null(),ptr::null(),0)})?;
    check(unsafe{WinHttpSetTimeouts(session.0,4000,4000,4000,4000)})?;
    let connection=Handle::new(unsafe{WinHttpConnect(session.0,wide("api.github.com").as_ptr(),443,0)})?;
    let request=Handle::new(unsafe{WinHttpOpenRequest(connection.0,wide("GET").as_ptr(),wide("/repos/YuukiRitoTeng/RustStart/releases/latest").as_ptr(),ptr::null(),ptr::null(),ptr::null(),0x00800000)})?;
    let headers=wide("Accept: application/vnd.github+json\r\n");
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
        if body.len()+read as usize>256*1024{return Err("版本信息过大".into());}
        body.extend_from_slice(&buffer[..read as usize]);
    }
    update::available(std::str::from_utf8(&body).map_err(|e|e.to_string())?,env!("CARGO_PKG_VERSION"))
}
