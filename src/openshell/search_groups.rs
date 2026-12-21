//! The source search menu displays its result categories separately and
//! expands a selected category without changing the actual item identity.
use crate::{Entry,Kind};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Category { Programs, ModernSettings, ControlPanel, Library(usize), Files }
impl Category{
    pub const ORDER:[Self;4]=[Self::Programs,Self::ModernSettings,Self::ControlPanel,Self::Files];
    pub fn of(entry:&Entry)->Self{
        match entry.kind{
            Kind::App=>Self::Programs,Kind::File=>Self::Files,
            Kind::Setting if entry.target.starts_with("ruststart-setting:")||entry.target.starts_with("ms-settings:")=>Self::ModernSettings,
            Kind::Setting=>Self::ControlPanel,
        }
    }
    pub fn label(self,scopes:&[Scope])->String{
        match self{Self::Programs=>"应用",Self::ModernSettings=>"系统设置",Self::ControlPanel=>"控制面板",Self::Library(i)=>scopes.get(i).map_or("文件",|s|s.name.as_str()),Self::Files=>"文件"}.to_owned()
    }
}
/// Actual Windows library locations, including redirected user folders.
#[derive(Clone,Debug)]
pub struct Scope{pub name:String,pub roots:Vec<String>}
fn normalize(path:&str)->String{path.replace('/',"\\").trim_end_matches('\\').to_lowercase()}
fn contains(root:&str,path:&str)->bool{
    let root=normalize(root);let path=normalize(path);
    !root.is_empty()&&(path==root||path.strip_prefix(&root).is_some_and(|rest|rest.starts_with('\\')))
}
pub fn category(entry:&Entry,scopes:&[Scope])->Category{
    let basic=Category::of(entry);
    if basic!=Category::Files{return basic;}
    scopes.iter().position(|s|s.roots.iter().any(|root|contains(root,&entry.target))).map_or(Category::Files,Category::Library)
}
pub fn category_count(entries:&[Entry],scopes:&[Scope])->usize{
    let mut found=Vec::new();
    for entry in entries{
        let category=category(entry,scopes);
        if !found.contains(&category){found.push(category);}
    }
    found.len()
}
pub struct Section{pub category:Category,pub entries:Vec<Entry>,pub total:usize}
/// Preserve the ranked order within each category, and apply source classic
/// per-category limits or the viewport-sized Win7 budget supplied by the UI.
pub fn sections(entries:Vec<Entry>,collapsed:usize,expanded:usize,selection:Option<Category>)->Vec<Section>{
    sections_with_scopes(entries,collapsed,expanded,selection,&[])
}
pub fn sections_with_scopes(entries:Vec<Entry>,collapsed:usize,expanded:usize,selection:Option<Category>,scopes:&[Scope])->Vec<Section>{
    let mut rows=Vec::new();
    let ordered=Category::ORDER[..3].iter().copied().chain((0..scopes.len()).map(Category::Library)).chain([Category::Files]);
    for group in ordered{
        let matches=entries.iter().filter(|entry|category(entry,scopes)==group);
        let total=matches.clone().count();
        if total==0{continue;}
        let limit=if selection==Some(group){expanded}else{collapsed};
        if limit==0{continue;}
        rows.push(Section{category:group,total,entries:matches.take(limit).cloned().collect()});
    }
    rows
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn actual_library_roots_are_boundary_matched(){
        let scopes=[Scope{name:"Docs".into(),roots:vec![r"D:\Docs".into(),r"E:\Work".into()]}];
        let file=|path:&str|Entry::new("File",path,Kind::File);
        assert_eq!(category(&file(r"D:\DOCS\report.docx"),&scopes),Category::Library(0));
        assert_eq!(category(&file(r"E:/Work/report.docx"),&scopes),Category::Library(0));
        assert_eq!(category(&file(r"D:\Docs2\report.docx"),&scopes),Category::Files);
        assert_eq!(sections_with_scopes(vec![file(r"D:\Docs\a"),file(r"D:\Docs2\b")],3,5,None,&scopes).len(),2);
    }
    #[test]fn category_expansion_keeps_identity_and_ranking(){
        let mut entries=(0..15).map(|i|Entry::new(format!("app {i}"),format!("app-{i}"),Kind::App)).collect::<Vec<_>>();
        entries.push(Entry::new("display","ruststart-setting:display",Kind::Setting));
        entries.push(Entry::new("control","::{x}",Kind::Setting));
        let grouped=sections(entries,3,10,Some(Category::Programs));
        assert_eq!(grouped[0].entries.len(),10);
        assert_eq!(grouped[0].entries[9].target,"app-9");
        assert_eq!(grouped[0].total,15);
        assert_eq!(grouped[1].category,Category::ModernSettings);
        assert_eq!(grouped[2].category,Category::ControlPanel);
    }
}
