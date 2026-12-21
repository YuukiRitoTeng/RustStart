#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod shell_port;
#[cfg(windows)]
mod jump_port;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod lifecycle;
#[cfg(windows)]
mod modern_port;
#[cfg(windows)]
mod catalog_watch;
#[cfg(windows)]
mod skin_port;
#[cfg(windows)]
mod menu_sound;
#[cfg(windows)]
mod update_port;

#[cfg(windows)]
fn main() {
    let args=std::env::args_os().skip(1).collect::<Vec<_>>();
    let command=args.first().and_then(|v|v.to_str());
    let result=match command{
        Some("--pin-file")=>if args.len()==2{lifecycle::pin_file(std::path::Path::new(&args[1]))}else{Err("需要一个文件路径".into())},
        Some("--register-pin-menu")=>lifecycle::pin_menu(true),
        Some("--unregister-pin-menu")=>lifecycle::pin_menu(false),
        Some("--enable-autostart")=>lifecycle::autostart(true),
        Some("--disable-autostart")=>lifecycle::autostart(false),
        Some("--startup")=>{
            // Match Open-Shell's autorun setting and retain the native menu
            // if a configuration file cannot be read.
            match ruststart::openshell::runtime_settings::load(){
                Ok(settings) if settings.boolean("AutoStart",true)&&!hooks::instance_running()=>ui::run(true,None),
                Ok(_)=>{},Err(e)=>lifecycle::report(&e.to_string()),
            }
            Ok(())
        }
        Some("--toggle")|Some("--open")|Some("--settings")|Some("--reloadsettings")|Some("--exit")=>{
            use hooks::InstanceAction::*;
            let action=match command{Some("--toggle")=>Toggle,Some("--open")=>Open,Some("--settings")=>Settings,Some("--reloadsettings")=>Reload,_=>Exit};
            if !hooks::signal_instance(action)&&!matches!(action,Reload|Exit){ui::run(true,Some(action));}
            Ok(())
        }
        Some("--replace-start")=>{
            if !hooks::instance_running(){ui::run(true,None);}
            Ok(())
        }
        None|Some("--preview")=>{ui::run(false,None);Ok(())}
        _=>Err("无法识别的启动参数".into()),
    };
    if let Err(error)=result{lifecycle::report(&error);std::process::exit(1);}
}

#[cfg(not(windows))]
fn main() { eprintln!("RustStart's native interface requires Windows 11."); }
