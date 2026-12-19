//! Core ProgramsTree.cpp behavior, independent of HWND, COM and GPUI.
//! The Windows Shell reader supplies identities and localized display names.
//! Matches Open-Shell's dual-source merge, ordering and Apps folder semantics.
use std::cmp::Ordering;

pub const FNV_HASH0: u32 = 0x811c9dc5;
const FNV_PRIME: u32 = 16777619;

pub fn fnv_wide(text: &str, state: u32) -> u32 {
    text.encode_utf16().flat_map(u16::to_le_bytes)
        .fold(state, |hash, b| (hash ^ u32::from(b)).wrapping_mul(FNV_PRIME))
}
pub fn root_order_hash() -> u32 { fnv_wide("#", FNV_HASH0) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellProgram {
    /// SID-independent parsing identity (PIDL-associated target in Windows).
    pub target: String,
    pub display_name: String,
    pub relative_parsing_name: String,
    pub is_folder: bool,
    pub hidden: bool,
    pub is_modern: bool,
    pub is_desktop_app: bool,
    pub is_new: bool,
    pub in_programs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramItem {
    pub primary: ShellProgram,
    /// Same relative name in the common folder. Both folder identities must be
    /// retained to merge their children on expansion.
    pub secondary: Option<ShellProgram>,
    pub is_new: bool,
    pub is_apps_folder: bool,
    pub order: usize,
}

impl ProgramItem {
    pub fn name_hash(&self) -> u32 {
        let p = &self.primary;
        let key = if p.is_modern || p.relative_parsing_name.is_empty() { &p.display_name } else { &p.relative_parsing_name };
        let start = if p.in_programs { fnv_wide("\\", FNV_HASH0) } else { FNV_HASH0 };
        fnv_wide(&key.to_uppercase(), start)
    }
    pub fn folder_hash(&self) -> Option<u32> {
        if !self.primary.is_folder { None }
        else if self.is_apps_folder { Some(fnv_wide("?Apps", root_order_hash())) }
        else { Some(fnv_wide(&self.primary.target, root_order_hash())) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SavedOrder {
    #[default]
    Automatic,
    Explicit(Vec<u32>),
}
impl SavedOrder {
    pub fn from_hashes(hashes: Vec<u32>) -> Self {
        // C++ multi-character literal 'AUTO' is 0x4155544f in MSVC.
        if hashes == [0x4155544f] { Self::Automatic } else { Self::Explicit(hashes) }
    }
}

fn visible(p: &ShellProgram, hide_modern: bool) -> bool {
    !p.hidden && !(p.is_modern && (hide_modern || p.is_desktop_app))
}

fn make_item(p: ShellProgram) -> ProgramItem {
    let is_new = p.is_new;
    ProgramItem { primary:p,secondary:None,is_new,is_apps_folder:false,order:0 }
}

/// AddFirstFolder/AddSecondFolder. Common tree entries are associated with
/// existing user entries instead of discarding the common path.
pub fn merge_programs(
    user: impl IntoIterator<Item=ShellProgram>,
    common: impl IntoIterator<Item=ShellProgram>,
    include_common: bool,
    hide_modern: bool,
) -> Vec<ProgramItem> {
    let mut items: Vec<_> = user.into_iter().filter(|p| visible(p,hide_modern)).map(make_item).collect();
    if include_common {
        for p in common.into_iter().filter(|p| visible(p,hide_modern)) {
            let item=make_item(p);
            if let Some(existing)=items.iter_mut().find(|entry| entry.name_hash()==item.name_hash()) {
                existing.is_new |= item.is_new;
                existing.secondary=Some(item.primary);
            } else { items.push(item); }
        }
    }
    items
}

pub fn apps_folder(label: String, is_new: bool) -> ProgramItem {
    let mut item=make_item(ShellProgram {
        target:"?Apps".into(),display_name:label,relative_parsing_name:"?Apps".into(),
        is_folder:true,hidden:false,is_modern:false,is_desktop_app:false,
        is_new,in_programs:false,
    });
    item.is_apps_folder=true;
    item
}

/// Mirrors CmpTreeItems. The comparison callback must use the user's Windows
/// locale and logical/extension sorting settings (CompareString/StrCmpLogicalW).
pub fn sort_programs(
    items: &mut [ProgramItem],
    saved: &SavedOrder,
    folders_first: bool,
    compare_names: impl Fn(&str,&str)->Ordering
) {
    for item in items.iter_mut() {
        item.order=match saved {
            SavedOrder::Automatic=>0,
            SavedOrder::Explicit(order)=>order.iter().position(|h| *h==item.name_hash()).unwrap_or(32768),
        };
    }
    items.sort_by(|a,b| {
        a.order.cmp(&b.order)
            .then_with(|| if folders_first { b.primary.is_folder.cmp(&a.primary.is_folder) } else { a.primary.is_folder.cmp(&b.primary.is_folder) })
            .then_with(|| a.is_apps_folder.cmp(&b.is_apps_folder))
            .then_with(|| compare_names(&a.primary.display_name,&b.primary.display_name))
    });
}

/// The actual visible tree rows after expanding branches, without eagerly
/// walking closed folders. A path cycle (including linked folders) terminates
/// at the repeated ancestor; no unbounded UI recursion.
pub fn flatten_visible<'a,T>(
    roots:&'a[T],
    identity:impl Fn(&T)->String,
    children:impl Fn(&T)->Option<&'a[T]>,
)->Vec<(&'a T,usize)>{
    fn walk<'a,T>(nodes:&'a[T],depth:usize,identity:&impl Fn(&T)->String,children:&impl Fn(&T)->Option<&'a[T]>,parents:&mut std::collections::HashSet<String>,out:&mut Vec<(&'a T,usize)>){
        if depth>=16{return;}
        for node in nodes{
            out.push((node,depth));
            if let Some(children_nodes)=children(node){
                let id=identity(node);
                if parents.insert(id.clone()){
                    walk(children_nodes,depth+1,identity,children,parents,out);
                    parents.remove(&id);
                }
            }
        }
    }
    let mut out=Vec::new();
    walk(roots,0,&identity,&children,&mut std::collections::HashSet::new(),&mut out);
    out
}
#[cfg(test)]
mod tests {
    #[test]
    fn visible_tree_keeps_closed_folders_and_terminates_cycles(){
        use std::collections::HashMap;
        let roots=["A","B"];
        let children=HashMap::from([("A",vec!["a1","A"]),("a1",vec!["leaf"])]);
        let rows=super::flatten_visible(&roots,|s|s.to_string(),|s|children.get(s).map(Vec::as_slice));
        assert_eq!(rows.into_iter().map(|(s,d)|(*s,d)).collect::<Vec<_>>(),[("A",0),("a1",1),("leaf",2),("A",1),("B",0)]);
    }
    use super::*;
    fn program(target:&str,name:&str,folder:bool)->ShellProgram {
        ShellProgram { target:target.into(),display_name:name.into(),relative_parsing_name:name.into(),is_folder:folder,
            hidden:false,is_modern:false,is_desktop_app:false,is_new:false,in_programs:true }
    }
    #[test]
    fn merged_folders_preserve_both_paths_and_new_status() {
        let mut other=program("common/Tools","tools",true); other.is_new=true;
        let merged=merge_programs([program("user/Tools","Tools",true)],[other],true,false);
        assert_eq!(merged.len(),1);
        assert_eq!(merged[0].primary.target,"user/Tools");
        assert_eq!(merged[0].secondary.as_ref().unwrap().target,"common/Tools");
        assert!(merged[0].is_new);
    }
    #[test]
    fn common_and_modern_settings() {
        let mut hidden=program("hidden","Hidden",false); hidden.hidden=true;
        let mut modern=program("modern","Modern",false); modern.is_modern=true;
        let mut desktop=modern.clone(); desktop.is_desktop_app=true;
        let items=merge_programs([hidden,modern,desktop],[program("common","Common",false)],false,true);
        assert!(items.is_empty());
    }
    #[test]
    fn saved_order_then_folders_then_apps() {
        let mut items=merge_programs([program("a","A",false),program("b","B",true),program("c","C",true)],[],false,false);
        items.push(apps_folder("Apps".into(),false));
        let first=items[0].name_hash();
        sort_programs(&mut items,&SavedOrder::Explicit(vec![first]),true,str::cmp);
        assert_eq!(items.iter().map(|i|i.primary.display_name.as_str()).collect::<Vec<_>>(),["A","B","C","Apps"]);
        sort_programs(&mut items,&SavedOrder::Automatic,true,str::cmp);
        assert_eq!(items.iter().map(|i|i.primary.display_name.as_str()).collect::<Vec<_>>(),["B","C","Apps","A"]);
        assert_eq!(SavedOrder::from_hashes(vec![0x4155544f]),SavedOrder::Automatic);
    }
}
