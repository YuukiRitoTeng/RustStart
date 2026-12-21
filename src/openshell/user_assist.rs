//! UserAssist format and ranking from ItemManager.h / MenuContainer.cpp.
//! The Windows adapter only reads the current user's usage data.

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Usage { pub rank:f32, pub timestamp:u64 }

pub fn rot13(value:&str)->String {
    value.chars().map(|c|match c {
        'A'..='Z'=>char::from(b'A'+(c as u8-b'A'+13)%26),
        'a'..='z'=>char::from(b'a'+(c as u8-b'a'+13)%26),
        _=>c,
    }).collect()
}
pub fn usage(data:&[u8])->Option<Usage> {
    // Upstream UserAssistData is exactly 72 bytes, including its final pad.
    let data:&[u8;72]=data.try_into().ok()?;
    let read32=|offset:usize|u32::from_le_bytes(data[offset..offset+4].try_into().unwrap());
    let count=read32(4)as i32;
    let last=read32(56)as usize;
    let timestamp=u64::from_le_bytes(data[60..68].try_into().unwrap());
    if count<0||last>=10||timestamp==0{return None;}
    let mut rank=count as f32/10.;
    for i in 0..10 {
        let h=f32::from_bits(read32(16+4*((last+10-i)%10)));
        if !(0.0..=1.0).contains(&h){break;}
        rank+=h*(0.95-0.07*i as f32);
    }
    (rank>0.).then_some(Usage{rank,timestamp})
}
pub fn ignored_link(name:&str)->bool {
    let name=name.rsplit(['\\','/']).next().unwrap_or(name).to_uppercase();
    ["DOCUMENTATION","HELP","INSTALL","MORE INFO","READ ME","READ FIRST","README","REMOVE","SETUP","SUPPORT","WHAT'S NEW"]
        .iter().any(|word|name.contains(word))
}
/// Source g_MfuIgnoreExes: exclude utility/installer targets even when
/// the Start-menu shortcut has a different display name.
pub fn ignored_executable(target: &str) -> bool {
    let name = target.rsplit(['\\','/']).next().unwrap_or(target).to_uppercase();
    ["APPLAUNCH.EXE","CONTROL.EXE","DFSVC.EXE","DLLHOST.EXE","GUESTMODEMSG.EXE",
     "HH.EXE","INSTALL.EXE","ISUNINST.EXE","LNKSTUB.EXE","MMC.EXE","MSHTA.EXE",
     "MSIEXEC.EXE","MSOOBE.EXE","RUNDLL32.EXE","SETUP.EXE","ST5UNST.EXE",
     "UNWISE.EXE","UNWISE32.EXE","WERFAULT.EXE","WINHLP32.EXE","WLRMDR.EXE","WUAPP.EXE"]
        .iter().any(|exe|name.contains(exe))
}
pub fn order(a:Usage,b:Usage)->std::cmp::Ordering {
    b.rank.total_cmp(&a.rank).then_with(||b.timestamp.cmp(&a.timestamp))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reference_layout() {
        let mut bytes=[0u8;72];
        bytes[4..8].copy_from_slice(&20i32.to_le_bytes());
        for i in 0..10{bytes[16+i*4..20+i*4].copy_from_slice(&(-1f32).to_le_bytes());}
        bytes[16..20].copy_from_slice(&0.5f32.to_le_bytes());
        bytes[60..68].copy_from_slice(&42u64.to_le_bytes());
        let v=usage(&bytes).unwrap();
        assert!((v.rank-2.475).abs()<0.0001);
        assert_eq!(v.timestamp,42);
        assert!(usage(&bytes[..71]).is_none());
        bytes[56..60].copy_from_slice(&10u32.to_le_bytes());
        assert!(usage(&bytes).is_none());
    }
    #[test] fn identities_and_sort() {
        assert_eq!(rot13(&rot13("AbC!中文\\Start.lnk")),"AbC!中文\\Start.lnk");
        assert!(ignored_link("C:\\Test\\Read Me.lnk"));
        assert!(ignored_executable(r"C:\Windows\System32\control.exe"));
        assert!(!ignored_executable("calc.exe"));
        assert!(!ignored_link("C:\\Test\\Calculator.lnk"));
        assert!(order(Usage{rank:3.,timestamp:1},Usage{rank:2.,timestamp:5}).is_lt());
        assert!(order(Usage{rank:2.,timestamp:6},Usage{rank:2.,timestamp:5}).is_lt());
    }
}
