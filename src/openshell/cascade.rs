//! MenuContainer popup placement in a monitor's logical work area. A child
//! chooses the preferred side of its parent, flips when space runs out, and
//! never extends behind the taskbar. Coordinates may be negative on multi-monitors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x:f32, pub y:f32, pub width:f32, pub height:f32 }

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
    #[test]fn narrow_displays_clamp_size_and_edges(){
        let work=area(0.,40.,250.,300.);
        let(p,_)=place(area(20.,40.,220.,280.),work,200.,400.,640.,false);
        assert_eq!(p,work);
    }
}
