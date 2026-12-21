//! Source ItemManager-style immediate cache lookup and delayed icon work.
//! A bounded batch runs outside the GPUI thread; stale generations cannot
//! overwrite a changed icon preference.
use std::{collections::{HashMap,HashSet},path::PathBuf};
use super::{RowAction,Node,RuntimeSettings};
#[derive(Default)]
pub(super) struct IconQueue{
    results:HashMap<String,Option<PathBuf>>,pending:bool,generation:u64,
}
pub(super) type Request=(String,bool);
impl IconQueue{
    pub fn reset(&mut self){
        self.generation=self.generation.wrapping_add(1);
        self.results.clear();self.pending=false;
    }
    pub fn path(&self,node:&Node)->Option<PathBuf>{
        self.results.get(node.target()).and_then(|p|p.clone()).or_else(||node.icon.clone())
    }
    pub fn entry(&self,entry:&ruststart::Entry)->Option<PathBuf>{
        self.results.get(&entry.target).and_then(|p|p.clone()).or_else(||entry.icon.clone())
    }
    fn command_key(item:&ruststart::openshell::custom_menu::MenuItem)->Option<String>{
        if let Some(location)=&item.icon{
            if location.eq_ignore_ascii_case("none"){return None;}
            return Some(format!("ruststart-icon:{location}"));
        }
        if let Some(folder)=item.standard.and_then(|s|s.folders.first()){
            return Some(format!("ruststart-folder-icon:{folder}"));
        }
        item.link.clone()
    }
    pub fn command(&self,item:&ruststart::openshell::custom_menu::MenuItem)->Option<PathBuf>{
        self.results.get(&Self::command_key(item)?)?.clone()
    }
    pub fn request(settings:&RuntimeSettings,node:&Node)->Option<Request>{
        if node.item.is_apps_folder{return None;}
        let invert=node.item.primary.is_modern&&settings.boolean("InvertMetroIcons",false);
        (node.icon.is_none()||invert).then(||(node.target().to_owned(),invert))
    }
    pub fn for_row(settings:&RuntimeSettings,row:&RowAction)->Option<Request>{
        match row{
            RowAction::Node(n,_)=>Self::request(settings,n),
            RowAction::Command(item)=>Self::command_key(item).map(|key|(key,false)),
            RowAction::Search(e) if e.kind==ruststart::Kind::App&&e.icon.is_none()=>Some((e.target.clone(),false)),
            _=>None,
        }
    }
    pub fn start(&mut self,requests:impl IntoIterator<Item=Request>)->Option<(u64,Vec<Request>)>{
        if self.pending{return None;}
        let mut seen=HashSet::new();
        let batch=requests.into_iter().filter(|(target,_)|!self.results.contains_key(target)&&seen.insert(target.clone())).take(48).collect::<Vec<_>>();
        if batch.is_empty(){return None;}
        self.pending=true;Some((self.generation,batch))
    }
    pub fn complete(&mut self,generation:u64,icons:Vec<(String,Option<PathBuf>)>)->bool{
        if generation!=self.generation{return false;}
        self.pending=false;self.results.extend(icons);true
    }
}
pub(super) fn resolve(requests:Vec<Request>)->Vec<(String,Option<PathBuf>)>{
    requests.into_iter().map(|(target,invert)|{
        let icon=if let Some(location)=target.strip_prefix("ruststart-icon:"){crate::platform::custom_icon(location)}
        else if let Some(folder)=target.strip_prefix("ruststart-folder-icon:"){
            crate::shell_port::known_targets(&[folder.to_owned()]).ok().and_then(|targets|targets.first().and_then(|path|crate::platform::icon_for_target(path)))
        }else{crate::platform::icon_for_target(&target)};
        let result=icon.map(|path|if invert{crate::platform::monochrome_icon(&path).unwrap_or(path)}else{path});
        (target,result)
    }).collect()
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn queue_deduplicates_and_rejects_stale_results(){
        let mut queue=IconQueue::default();
        let (generation,batch)=queue.start(vec![("same".into(),false),("same".into(),false)]).unwrap();
        assert_eq!(batch.len(),1);assert!(queue.start(vec![("next".into(),false)]).is_none());
        queue.reset();
        assert!(!queue.complete(generation,vec![("same".into(),None)]));
        let (generation,_)=queue.start(vec![("same".into(),true)]).unwrap();
        assert!(queue.complete(generation,vec![("same".into(),None)]));
        assert!(queue.start(vec![("same".into(),true)]).is_none());
    }
}
