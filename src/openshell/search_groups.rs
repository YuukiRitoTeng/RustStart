//! The source search menu displays its result categories separately and
//! expands a selected category without changing the actual item identity.
use crate::{Entry,Kind};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Category { Programs, ModernSettings, ControlPanel, Files }
impl Category{
    pub const ORDER:[Self;4]=[Self::Programs,Self::ModernSettings,Self::ControlPanel,Self::Files];
    pub fn of(entry:&Entry)->Self{
        match entry.kind{
            Kind::App=>Self::Programs,Kind::File=>Self::Files,
            Kind::Setting if entry.target.starts_with("ruststart-setting:")||entry.target.starts_with("ms-settings:")=>Self::ModernSettings,
            Kind::Setting=>Self::ControlPanel,
        }
    }
    pub fn label(self)->&'static str{
        match self{Self::Programs=>"应用",Self::ModernSettings=>"系统设置",Self::ControlPanel=>"控制面板",Self::Files=>"文件"}
    }
}
pub struct Section{pub category:Category,pub entries:Vec<Entry>,pub total:usize}
/// Preserve the ranked order within each category, and apply source classic
/// per-category limits or the viewport-sized Win7 budget supplied by the UI.
pub fn sections(entries:Vec<Entry>,collapsed:usize,expanded:usize,selection:Option<Category>)->Vec<Section>{
    let mut rows=Vec::new();
    for category in Category::ORDER{
        let matches=entries.iter().filter(|entry|Category::of(entry)==category);
        let total=matches.clone().count();
        if total==0{continue;}
        let limit=if selection==Some(category){expanded}else{collapsed};
        if limit==0{continue;}
        rows.push(Section{category,total,entries:matches.take(limit).cloned().collect()});
    }
    rows
}
#[cfg(test)]
mod tests{
    use super::*;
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
