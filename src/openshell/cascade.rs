//! MenuContainer popup placement in a monitor's logical work area. A child
//! chooses the preferred side of its parent, flips when space runs out, and
//! never extends behind the taskbar. Coordinates may be negative on multi-monitors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x:f32, pub y:f32, pub width:f32, pub height:f32 }

/// Source OpenSubMenu options: per-menu flags and the three inherited flags
/// are distinct. OPEN_UP_CHILDREN and SORT_ZA_CHILDREN affect descendants,
/// not the submenu in which they are declared.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Policy{
    pub open_up:bool,pub open_up_children:bool,pub sort_za:bool,pub sort_za_children:bool,
    pub no_extensions:bool,pub single_expand:bool,pub track_recent:bool,pub sort_once:bool,
}
impl Policy{
    pub fn child(self,item:Option<&super::custom_menu::MenuItem>)->Self{
        let flag=|name|item.is_some_and(|i|i.has_flag(name));
        let programs=item.is_some_and(|i|i.is_command("programs")||i.is_command("apps"));
        Self{
            open_up:self.open_up_children||flag("OPEN_UP"),
            open_up_children:self.open_up_children||flag("OPEN_UP_CHILDREN"),
            sort_za:self.sort_za_children||flag("SORT_ZA"),
            sort_za_children:self.sort_za_children||flag("SORT_ZA_CHILDREN"),
            no_extensions:self.no_extensions||flag("NOEXTENSIONS"),
            single_expand:flag("SINGLE_EXPAND"),
            track_recent:(self.track_recent||programs||flag("TRACK_RECENT"))&&!flag("NOTRACK_RECENT"),
            sort_once:flag("SORT_ONCE"),
        }
    }
}
pub fn hide_extension(name:&str)->&str{
    name.rsplit_once('.').filter(|(stem,ext)|!stem.is_empty()&&!ext.is_empty()&&!ext.contains(['/', '\\'])).map_or(name,|(stem,_)|stem)
}
pub fn place(parent:Area, work:Area, y:f32, width:f32, height:f32, prefer_left:bool)->(Area,bool){
    let w=width.max(1.).min(work.width.max(1.));
    let h=height.max(1.).min(work.height.max(1.));
    let left=(parent.x-work.x).max(0.);
    let right=(work.x+work.width-parent.x-parent.width).max(0.);
    let open_left=match (left>=w,right>=w){
        (true,true)=>prefer_left,(true,false)=>true,(false,true)=>false,(false,false)=>left>right,
    };
    let x=if open_left{parent.x-w}else{parent.x+parent.width};
    (Area{x:x.clamp(work.x,(work.x+work.width-w).max(work.x)),
        y:y.clamp(work.y,(work.y+work.height-h).max(work.y)),width:w,height:h},open_left)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn area(x:f32,y:f32,width:f32,height:f32)->Area{Area{x,y,width,height}}
    #[test]fn cascade_flips_and_stays_inside_work_area(){
        let work=area(-1920.,0.,1920.,1040.);
        let (p,left)=place(area(-400.,200.,390.,500.),work,900.,280.,400.,false);
        assert!(left);assert_eq!(p,area(-680.,640.,280.,400.));
        let (p,left)=place(area(-1910.,30.,320.,500.),work,-10.,280.,400.,true);
        assert!(!left);assert_eq!(p,area(-1590.,0.,280.,400.));
    }
    #[test]fn menu_flags_follow_source_inheritance(){
        use crate::openshell::custom_menu::{parse_menu,MenuStyle,MenuOptions};
        let layout=parse_menu(MenuStyle::Classic1,"Items=X\nX.Settings=OPEN_UP_CHILDREN,SORT_ZA_CHILDREN,NOEXTENSIONS,SINGLE_EXPAND,TRACK_RECENT\nX.Items=Y\nY.Settings=NOTRACK_RECENT",MenuOptions::default());
        let x=&layout.items[0];let p=Policy::default().child(Some(x));
        assert!(!p.open_up&&!p.sort_za&&p.single_expand&&p.track_recent&&p.no_extensions);
        let next=p.child(Some(&x.children[0]));
        assert!(next.open_up&&next.sort_za&&next.no_extensions&&!next.single_expand&&!next.track_recent);
        assert_eq!(hide_extension("报告.docx"),"报告");assert_eq!(hide_extension(".gitignore"),".gitignore");
    }
    #[test]fn narrow_displays_clamp_size_and_edges(){
        let work=area(0.,40.,250.,300.);
        let(p,_)=place(area(20.,40.,220.,280.),work,200.,400.,640.,false);
        assert_eq!(p,work);
    }
}
