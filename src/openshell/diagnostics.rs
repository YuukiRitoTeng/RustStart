//! LogManager.cpp categories and elapsed timestamps, with bounded local
//! storage. Deliberately never record query strings, commands, or filenames.
use std::{fs::{self,OpenOptions},io::{self,Write},path::Path,sync::{Mutex,OnceLock},time::Instant};
pub const OPEN:u32=0x001;
pub const ITEMS:u32=0x002;
pub const EXECUTE:u32=0x004;
pub const SEARCH:u32=0x040;
pub const ALL:u32=0xFFF;
const LIMIT:u64=512*1024;

fn append(path:&Path,line:&str)->io::Result<()>{
    let _guard=LOCK.lock().map_err(|_|io::Error::other("diagnostic log lock poisoned"))?;
    if let Some(parent)=path.parent(){fs::create_dir_all(parent)?;}
    if fs::metadata(path).is_ok_and(|m|m.len()+line.len() as u64>LIMIT){
        let backup=path.with_extension("previous.log");
        match fs::remove_file(&backup){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)}
        fs::rename(path,backup)?;
    }
    let mut file=OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}
static LOCK:Mutex<()>=Mutex::new(());
static START:OnceLock<Instant>=OnceLock::new();
pub fn path()->io::Result<std::path::PathBuf>{Ok(crate::config_dir()?.join("diagnostics.log"))}
/// Logs only internal fixed event names and numeric counters.
pub fn event(mask:u32,category:u32,event:&'static str,value:u64){
    if mask&category==0{return;}
    let elapsed=START.get_or_init(Instant::now).elapsed().as_millis();
    if let Ok(path)=path(){
        let _=append(&path,&format!("{elapsed:>9}ms [{category:03X}] {event}={value}\n"));
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn rotates_and_preserves_previous_log(){
        let path=std::env::temp_dir().join(format!("ruststart-log-{}-{}.log",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::write(&path,vec![b'a';LIMIT as usize]).unwrap();
        append(&path,"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(),"new\n");
        let previous=path.with_extension("previous.log");
        assert_eq!(fs::metadata(&previous).unwrap().len(),LIMIT);
        fs::remove_file(path).unwrap();fs::remove_file(previous).unwrap();
    }
}
