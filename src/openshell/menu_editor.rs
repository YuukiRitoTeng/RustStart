//! Structured editing of the original menu configuration, not the expanded
//! rendered menu (which would drop disabled Win7 entries and unknown fields).
use super::{custom_menu::MenuStyle,settings_text::{SettingsText,eq_key,tokens,MAX_TREE_DEPTH}};

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Row{
    pub group:String,
    pub index:usize,
    pub count:usize,
    pub name:String,
    pub command:String,
    pub label:String,
    pub disabled:bool,
    pub depth:usize,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{Up,Down,Remove,Toggle}
fn win7_count(doc:&SettingsText,max:usize)->usize{
    (1..=max).take_while(|i|{
        let prefix=format!("Item{i}");
        doc.find(&format!("{prefix}.Command")).is_some()||doc.find(&format!("{prefix}.Link")).is_some()
            ||doc.find(&format!("{prefix}.Settings")).is_some_and(|s|tokens(s,"|, ;\t").iter().any(|f|eq_key(f,"ITEM_DISABLED")))
    }).count()
}
pub fn rows(style:MenuStyle,text:&str)->Vec<Row>{
    let doc=SettingsText::parse(text);
    let mut rows=Vec::new();
    fn row(doc:&SettingsText,group:&str,name:String,index:usize,count:usize,depth:usize)->Row{
        let command=doc.find(&format!("{name}.Command")).or_else(||doc.find(&format!("{name}.Link"))).unwrap_or(&name).to_owned();
        let label=doc.find(&format!("{name}.Label")).unwrap_or(&command).to_owned();
        let disabled=doc.find(&format!("{name}.Settings")).is_some_and(|s|tokens(s,"|, ;\t").iter().any(|f|eq_key(f,"ITEM_DISABLED")));
        Row{group:group.into(),index,count,name,command,label,disabled,depth}
    }
    if style==MenuStyle::Win7{
        let count=win7_count(&doc,text.lines().count());
        for i in 0..count{rows.push(row(&doc,"Items",format!("Item{}",i+1),i,count,0));}
    }else{
        fn descend(doc:&SettingsText,group:&str,depth:usize,parents:&mut Vec<String>,out:&mut Vec<Row>){
            if depth>=MAX_TREE_DEPTH{return;}
            let names=tokens(doc.find(group).unwrap_or(""),", \t");
            let count=names.len();
            for(index,name)in names.into_iter().enumerate(){
                if parents.iter().any(|p|eq_key(p,&name)){continue;}
                out.push(row(doc,group,name.clone(),index,count,depth));
                parents.push(name.clone());descend(doc,&format!("{name}.Items"),depth+1,parents,out);parents.pop();
            }
        }
        descend(&doc,"Items",0,&mut Vec::new(),&mut rows);
    }
    rows
}
fn replace_value(text:&str,key:&str,value:&str)->String{
    let mut lines=text.lines().map(str::to_owned).collect::<Vec<_>>();
    if let Some(last)=lines.iter().rposition(|line|line.split_once('=').is_some_and(|(k,_)|eq_key(k.trim(),key))){lines[last]=format!("{key}={value}");}
    else{lines.push(format!("{key}={value}"));}
    lines.join("\n")+"\n"
}
fn token_list(names:&[String])->String{
    names.iter().map(|n|if n.contains([',',' ','\t']){format!("\"{n}\"")}else{n.clone()}).collect::<Vec<_>>().join(", ")
}
pub fn edit(style:MenuStyle,text:&str,row:&Row,action:Action)->Option<String>{
    let doc=SettingsText::parse(text);
    if style==MenuStyle::Win7{
        let count=win7_count(&doc,text.lines().count());
        if row.index>=count||row.name!=format!("Item{}",row.index+1){return None;}
        if action==Action::Toggle{
            let key=format!("{}.Settings",row.name);
            let mut flags=tokens(doc.find(&key).unwrap_or(""),"|, ;\t");
            if flags.iter().any(|f|eq_key(f,"ITEM_DISABLED")){flags.retain(|f|!eq_key(f,"ITEM_DISABLED"));}
            else{flags.push("ITEM_DISABLED".into());}
            return Some(replace_value(text,&key,&flags.join("|")));
        }
        // Renumber all properties simultaneously so custom/unknown fields
        // remain attached to their row and there are no ItemN gaps.
        let mut order=(1..=count).collect::<Vec<_>>();
        match action{Action::Up if row.index>0=>order.swap(row.index,row.index-1),Action::Down if row.index+1<count=>order.swap(row.index,row.index+1),Action::Remove=>{order.remove(row.index);},_=>return None}
        let mut output=Vec::new();
        for line in text.lines(){
            if let Some((key,value))=line.split_once('='){
                if let Some((prefix,field))=key.trim().split_once('.'){
                    if let Some(old)=prefix.get(4..).filter(|_|prefix.get(..4).is_some_and(|s|s.eq_ignore_ascii_case("Item"))).and_then(|s|s.parse::<usize>().ok()).filter(|i|*i>=1&&*i<=count){
                        if let Some(new)=order.iter().position(|i|*i==old){output.push(format!("Item{}.{field}={value}",new+1));}
                        continue;
                    }
                }
            }
            output.push(line.into());
        }
        Some(output.join("\n")+"\n")
    }else{
        let mut names=tokens(doc.find(&row.group).unwrap_or(""),", \t");
        if names.get(row.index).is_none_or(|s|!eq_key(s,&row.name)){return None;}
        match action{Action::Up if row.index>0=>names.swap(row.index,row.index-1),Action::Down if row.index+1<names.len()=>names.swap(row.index,row.index+1),Action::Remove=>{names.remove(row.index);},_=>return None}
        Some(replace_value(text,&row.group,&token_list(&names)))
    }
}
/// Fields of IDD_CUSTOMMENU / IDD_CUSTOMMENU7 in source order. Other
/// properties and unsupported flags are kept byte-for-byte.
pub const EDIT_FIELDS:[&str;6]=["Command","Link","Label","Tip","Icon","Settings"];
pub fn fields_for_item(text:&str,row:&Row)->Vec<String>{
    let doc=SettingsText::parse(text);
    EDIT_FIELDS.iter().map(|field|doc.find_direct(&format!("{}.{field}",row.name)).unwrap_or("").to_owned()).collect()
}
pub fn edit_fields(style:MenuStyle,text:&str,row:&Row,values:&[String])->Option<String>{
    if values.len()!=EDIT_FIELDS.len()||values.iter().any(|v|v.contains(['\r','\n','\0'])||v.len()>32768){return None;}
    if matches!(row.name.as_str(),"SEPARATOR"|"COLUMN_BREAK"|"COLUMN_PADDING"){return None;}
    if !rows(style,text).iter().any(|r|r.name==row.name&&r.group==row.group&&r.index==row.index){return None;}
    if style==MenuStyle::Win7&&values[0].trim().is_empty()&&values[1].trim().is_empty(){return None;}
    let mut updated=text.to_owned();
    for (field,value) in EDIT_FIELDS.iter().zip(values){
        let key=format!("{}.{field}",row.name);
        if !value.is_empty()||SettingsText::parse(&updated).find_direct(&key).is_some(){updated=replace_value(&updated,&key,value);}
    }
    Some(updated)
}
pub fn add(style:MenuStyle,text:&str,group:&str,command:&str)->Option<String>{
    // Only offer upstream standard commands in the visual editor. Arbitrary
    // user-entered commands/paths are still editable using the text view.
    if super::catalog::standard(command).is_none()&&!eq_key(command,"separator"){return None;}
    let doc=SettingsText::parse(text);
    if style==MenuStyle::Win7{
        if super::catalog::standard7(command).is_none()&&!eq_key(command,"separator"){return None;}
        let index=win7_count(&doc,text.lines().count())+1;
        Some(replace_value(text,&format!("Item{index}.Command"),command))
    }else{
        let mut names=tokens(doc.find(group).unwrap_or(""),", \t");
        if eq_key(command,"separator"){names.push("SEPARATOR".into());return Some(replace_value(text,group,&token_list(&names)));}
        let name=(1..=text.lines().count()+1).map(|i|format!("CustomItem{i}")).find(|name|!text.to_ascii_lowercase().contains(&name.to_ascii_lowercase()))?;
        names.push(name.clone());
        let text=replace_value(text,group,&token_list(&names));
        Some(replace_value(&text,&format!("{name}.Command"),command))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn win7_disabled_items_and_unknown_fields_follow_reorder(){
        let text="; preserved\nItem1.Command=computer\nItem1.Unknown=a\nItem2.Command=downloads\nItem2.Settings=NOEXPAND|ITEM_DISABLED\nItem3.Command=run\n";
        let r=rows(MenuStyle::Win7,text);
        assert_eq!(r.len(),3);assert!(r[1].disabled);
        let moved=edit(MenuStyle::Win7,text,&r[1],Action::Up).unwrap();
        assert!(moved.contains("Item2.Unknown=a")&&moved.contains("; preserved"));
        let r=rows(MenuStyle::Win7,&moved);
        assert_eq!(r[0].command,"downloads");
        let enabled=edit(MenuStyle::Win7,&moved,&r[0],Action::Toggle).unwrap();
        assert!(!rows(MenuStyle::Win7,&enabled)[0].disabled&&enabled.contains("NOEXPAND"));
        let removed=edit(MenuStyle::Win7,&enabled,&r[0],Action::Remove).unwrap();
        assert!(removed.contains("Item1.Unknown=a"));assert_eq!(rows(MenuStyle::Win7,&removed)[1].command,"run");
    }
    #[test]fn source_editor_fields_preserve_unknown_properties_and_validate_identity(){
        let text="Item1.Command=computer\nItem1.Icon=foo.dll,1\nItem1.Unknown=keep\nItem2.Command=run\n";
        let row=rows(MenuStyle::Win7,text).remove(0);let mut fields=fields_for_item(text,&row);
        fields[2]="My computer".into();fields[5]="NOEXPAND|CUSTOM_FLAG".into();
        let updated=edit_fields(MenuStyle::Win7,text,&row,&fields).unwrap();
        assert!(updated.contains("Item1.Unknown=keep")&&updated.contains("Item2.Command=run"));
        assert!(updated.contains("Item1.Label=My computer")&&updated.contains("Item1.Settings=NOEXPAND|CUSTOM_FLAG"));
        fields[2]="bad\nItem2.Command=shutdown".into();assert!(edit_fields(MenuStyle::Win7,text,&row,&fields).is_none());
    }
    #[test]fn classic_edit_only_changes_target_group(){
        let text="Items=A, P, SEPARATOR\nP.Items=B, \"C D\"\nB.Command=run\nC D.Command=help\n";
        let r=rows(MenuStyle::Classic2,text);assert_eq!(r[2].depth,1);
        let moved=edit(MenuStyle::Classic2,text,&r[3],Action::Up).unwrap();
        assert!(moved.contains("P.Items=\"C D\", B")&&moved.contains("Items=A, P, SEPARATOR"));
        let added=add(MenuStyle::Classic2,&moved,"P.Items","run").unwrap();
        assert!(added.contains("CustomItem1.Command=run"));assert_eq!(rows(MenuStyle::Classic2,&added).len(),6);
    }
}
