//! Open-Shell menu sound settings. A missing or disabled sound never affects
//! menu actions. Taskbar/Start-button hover sounds are intentionally untouched.
use ruststart::openshell::runtime_settings::RuntimeSettings;
use windows::{core::PCWSTR,Win32::{Media::Audio::{PlaySoundW,SND_ALIAS,SND_APPLICATION,SND_ASYNC,SND_FILENAME,SND_NODEFAULT,SND_SYSTEM},System::Environment::ExpandEnvironmentStringsW}};

fn is_wave(value:&str)->bool{
    std::path::Path::new(value).extension().is_some_and(|ext|ext.eq_ignore_ascii_case("wav"))
}
pub fn play(settings:&RuntimeSettings,key:&str){
    let Some(sound)=settings.text(key)else{return;};
    if sound.is_empty()||sound.eq_ignore_ascii_case("none")||sound.contains('\0'){return;}
    let mut data=crate::shell_port::wide(&sound);
    let mut flags=SND_ASYNC|SND_NODEFAULT|SND_SYSTEM;
    if is_wave(&sound){
        let count=unsafe{ExpandEnvironmentStringsW(PCWSTR(data.as_ptr()),None)}as usize;
        if count==0||count>32768{return;}
        let mut expanded=vec![0u16;count];
        let count=unsafe{ExpandEnvironmentStringsW(PCWSTR(data.as_ptr()),Some(&mut expanded))}as usize;
        if count==0||count>expanded.len(){return;}
        data=expanded;flags|=SND_FILENAME;
    }else{flags|=SND_ALIAS|SND_APPLICATION;}
    let _=unsafe{PlaySoundW(PCWSTR(data.as_ptr()),None,flags)};
}

#[cfg(test)]
mod tests{
    #[test]
    fn wave_extension_and_alias_are_distinguished(){
        assert!(super::is_wave(r"%SystemRoot%\Media\Windows.WAV"));
        assert!(!super::is_wave("MenuPopup"));
        assert!(!super::is_wave("my.wav.exe"));
    }
}
