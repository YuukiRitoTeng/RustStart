//! Shell directory change notifications, with one bounded/coalesced channel.
//! Watches user/common Start Menu and RustStart's own pin directory only.
use crate::shell_port::{self,wide};
use std::{sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::Duration};
use windows::{core::PCWSTR,Win32::{Foundation::{HANDLE,WAIT_OBJECT_0,WAIT_TIMEOUT},Storage::FileSystem::*,System::Threading::WaitForMultipleObjects}};
pub struct Watch(Arc<AtomicBool>);
impl Drop for Watch{fn drop(&mut self){self.0.store(true,Ordering::Release);}}
struct Notification(HANDLE);
impl Drop for Notification{fn drop(&mut self){unsafe{let _=FindCloseChangeNotification(self.0);}}}
impl Watch{
    pub fn start(settings:ruststart::openshell::runtime_settings::RuntimeSettings)->Result<(Self,async_channel::Receiver<()>),String>{
        let (tx,rx)=async_channel::bounded(1);
        let stop=Arc::new(AtomicBool::new(false));let worker=stop.clone();
        thread::Builder::new().name("ruststart-catalog-watch".into()).spawn(move||{
            let Ok(roots)=shell_port::watch_roots(&settings)else{return;};
            let flags=FILE_NOTIFY_CHANGE_FILE_NAME|FILE_NOTIFY_CHANGE_DIR_NAME|FILE_NOTIFY_CHANGE_LAST_WRITE|FILE_NOTIFY_CHANGE_CREATION;
            let mut notifications=Vec::new();
            for root in roots{
                let path=wide(&root.to_string_lossy());
                if let Ok(handle)=unsafe{FindFirstChangeNotificationW(PCWSTR(path.as_ptr()),true,flags)}{notifications.push(Notification(handle));}
            }
            while !worker.load(Ordering::Acquire)&&!tx.is_closed()&&!notifications.is_empty(){
                let handles=notifications.iter().map(|n|n.0).collect::<Vec<_>>();
                let result=unsafe{WaitForMultipleObjects(&handles,false,500)};
                if result==WAIT_TIMEOUT{continue;}
                let index=result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                if index>=notifications.len(){break;}
                if unsafe{FindNextChangeNotification(notifications[index].0)}.is_err(){notifications.swap_remove(index);}
                // A short burst (copying several shortcuts) only requires one refresh.
                thread::sleep(Duration::from_millis(250));
                let _=tx.try_send(());
            }
        }).map_err(|e|e.to_string())?;
        Ok((Self(stop),rx))
    }
}
