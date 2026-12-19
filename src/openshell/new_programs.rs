//! New-program eligibility from ItemManager::UpdateNewPrograms and IsPathUsed.
//! Times are Windows FILETIME ticks, and missing observations do not fabricate
//! a new installation. Packaged and desktop apps share the age rules.
pub const HOUR:u64=36_000_000_000;
pub const UNIX_EPOCH:u64=116_444_736_000_000_000;
#[derive(Clone,Copy,Debug)]
pub struct Candidate<'a>{
    pub name:&'a str,
    pub created:u64,
    pub target_changed:Option<u64>,
    pub packaged:bool,
    pub excluded:bool,
    pub used_since_creation:bool,
}
pub fn eligible(c:Candidate<'_>,now:u64,installed:u64,age:i64,highlight_apps:bool)->bool{
    if c.excluded||c.used_since_creation||(c.packaged&&!highlight_apps)||c.name.to_uppercase().contains("UNINSTALL"){return false;}
    let age=age.clamp(0,48) as u64;
    let recent=|t:u64|t!=0&&now.checked_sub(t).is_some_and(|elapsed|elapsed/HOUR<=age);
    if !recent(c.created){return false;}
    let stamp=if c.packaged{c.created}else{match c.target_changed{Some(t) if recent(t)=>t,_=>return false}};
    stamp.checked_sub(installed).is_some_and(|elapsed|elapsed/HOUR>=12)
}
pub fn used(record:&[u8;72],created:u64,packaged:bool)->bool{
    let count=i32::from_le_bytes(record[4..8].try_into().unwrap());
    let timestamp=u64::from_le_bytes(record[60..68].try_into().unwrap());
    if packaged{timestamp==0||timestamp>created}else{count>0&&timestamp>created}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn source_age_thresholds_and_filters(){
        let now=UNIX_EPOCH+100*HOUR;
        let mut c=Candidate{name:"Editor.lnk",created:now-HOUR,target_changed:Some(now-2*HOUR),packaged:false,excluded:false,used_since_creation:false};
        assert!(eligible(c,now,UNIX_EPOCH,48,true));
        c.target_changed=Some(now-49*HOUR);assert!(!eligible(c,now,UNIX_EPOCH,96,true));
        c.target_changed=Some(now-HOUR);assert!(!eligible(c,now,now-12*HOUR,48,true));
        c.used_since_creation=true;assert!(!eligible(c,now,UNIX_EPOCH,48,true));
        c.used_since_creation=false;c.packaged=true;c.target_changed=None;
        assert!(eligible(c,now,UNIX_EPOCH,48,true));
        assert!(!eligible(c,now,UNIX_EPOCH,48,false));
        c.name="Uninstall Editor.lnk";assert!(!eligible(c,now,UNIX_EPOCH,48,true));
    }
    #[test] fn usage_rules_distinguish_modern_and_desktop(){
        let mut bytes=[0;72];assert!(used(&bytes,100,true));assert!(!used(&bytes,100,false));
        bytes[4..8].copy_from_slice(&1i32.to_le_bytes());bytes[60..68].copy_from_slice(&101u64.to_le_bytes());
        assert!(used(&bytes,100,false));assert!(!used(&bytes,101,false));
    }
}
