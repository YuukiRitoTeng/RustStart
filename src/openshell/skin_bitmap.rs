//! Bitmap and mask handling for data-only Open-Shell skin resources.
//! Pixels use straight RGBA. UI adapters may convert to platform BGRA.
use std::sync::Arc;
const MAX_PIXELS:u32=4_194_304;
#[derive(Clone,Debug)]
pub struct Raster{pub width:u32,pub height:u32,pub rgba:Vec<u8>}
#[derive(Clone,Debug)]
pub struct Background{
    pub raster:Arc<Raster>,pub slices_x:Vec<u32>,pub slices_y:Vec<u32>,pub alpha:bool,
}
impl Raster{
    pub fn from_rgba(width:u32,height:u32,rgba:Vec<u8>)->Result<Self,String>{
        if width==0||height==0||width.checked_mul(height).is_none_or(|n|n>MAX_PIXELS)||rgba.len()!=width as usize*height as usize*4{return Err("皮肤位图尺寸无效".into());}
        Ok(Self{width,height,rgba})
    }
    pub fn solid(width:u32,height:u32,color:[u8;4])->Result<Self,String>{
        let count=width.checked_mul(height).filter(|n|*n<=MAX_PIXELS).ok_or("皮肤位图过大")?;
        Self::from_rgba(width,height,(0..count).flat_map(|_|color).collect())
    }
    pub fn copy_alpha(&mut self,mask:&Raster){for (pixel,mask) in self.rgba.chunks_exact_mut(4).zip(mask.rgba.chunks_exact(4)){pixel[3]=mask[3];}}
    pub fn tint(&mut self,mask:&Raster,colors:[[u8;4];3])->Result<(),String>{
        if (self.width,self.height)!=(mask.width,mask.height){return Err("皮肤位图与遮罩尺寸不一致".into());}
        for (pixel,mask) in self.rgba.chunks_exact_mut(4).zip(mask.rgba.chunks_exact(4)){
            let weights=[u32::from(mask[0])*u32::from(colors[0][3]),u32::from(mask[1])*u32::from(colors[1][3]),u32::from(mask[2])*u32::from(colors[2][3])];
            let original=65025u32.saturating_sub(weights.iter().sum());
            for c in 0..3{
                let value=u32::from(pixel[c])*original+(0..3).map(|i|u32::from(colors[i][c])*weights[i]).sum::<u32>();
                pixel[c]=(value/65025).min(255)as u8;
            }
        }
        Ok(())
    }
}
fn u32_at(data:&[u8],off:usize)->Option<u32>{Some(u32::from_le_bytes(data.get(off..off+4)?.try_into().ok()?))}
fn u16_at(data:&[u8],off:usize)->Option<u16>{Some(u16::from_le_bytes(data.get(off..off+2)?.try_into().ok()?))}
/// PE RT_BITMAP omits the 14-byte BMP file header. Common 24/32-bit
/// uncompressed DIBs are decoded without GDI, preserving native alpha bytes.
pub fn decode_dib(data:&[u8])->Result<Raster,String>{
    fn read(data:&[u8])->Option<Raster>{
        let header=if data.starts_with(b"BM"){14}else{0};
        let size=u32_at(data,header)?as usize;
        if size<40||header+size>data.len(){return None;}
        let width=u32_at(data,header+4)?as i32;let height=u32_at(data,header+8)?as i32;
        let bpp=u16_at(data,header+14)?;
        if width<=0||height==0||u16_at(data,header+12)?!=1||!matches!(bpp,24|32)||u32_at(data,header+16)?!=0{return None;}
        let width=width as u32;let rows=height.unsigned_abs();
        if width.checked_mul(rows)? >MAX_PIXELS{return None;}
        let bytes=usize::from(bpp/8);
        let stride=(width as usize*bytes+3)&!3usize;
        let offset=if header==14{u32_at(data,10)?as usize}else{header+size};
        if offset<header+size||offset.checked_add(stride.checked_mul(rows as usize)?)?>data.len(){return None;}
        let mut rgba=Vec::with_capacity(width as usize*rows as usize*4);
        let mut any_alpha=false;
        for y in 0..rows as usize{
            let sy=if height<0{y}else{rows as usize-y-1};
            let line=&data[offset+sy*stride..offset+(sy+1)*stride];
            for pixel in line[..width as usize*bytes].chunks_exact(bytes){
                let alpha=if bytes==4{pixel[3]}else{255};any_alpha|=alpha!=0;
                rgba.extend_from_slice(&[pixel[2],pixel[1],pixel[0],alpha]);
            }
        }
        // LoadImage represents 24-bit source bitmaps with an all-zero alpha
        // plane; source SkinManager treats that case as opaque.
        if !any_alpha{for p in rgba.chunks_exact_mut(4){p[3]=255;}}
        Raster::from_rgba(width,rows,rgba).ok()
    }
    read(data).ok_or("不支持或损坏的皮肤 DIB（需要未压缩 24/32 位）".into())
}
fn axis_map(src:u32,dest:u32,slices:&[u32],split:Option<u32>)->Vec<u32>{
    let valid=matches!(slices.len(),3|6)&&slices.iter().try_fold(0u32,|acc,v|acc.checked_add(*v))==Some(src);
    if !valid{return (0..dest).map(|d|((u64::from(d)*u64::from(src))/u64::from(dest)).min(u64::from(src-1))as u32).collect();}
    fn group(s:&[u32],offset:u32,d:u32,out:&mut Vec<u32>){
        let total=s.iter().sum::<u32>();
        if total==0||d==0{return;}
        let left=s[0].min(d);let right=s[2].min(d-left);
        let center=d-left-right;
        for (start,original,output) in [(0,s[0],left),(s[0],s[1],center),(s[0]+s[1],s[2],right)]{
            for i in 0..output{
                let x=if original==0{start.saturating_sub(1)}else{start+(u64::from(i)*u64::from(original)/u64::from(output))as u32};
                out.push(offset+x.min(total-1));
            }
        }
    }
    let mut out=Vec::with_capacity(dest as usize);
    if slices.len()==3{group(slices,0,dest,&mut out);}else{
        let first=slices[..3].iter().sum::<u32>();
        let second=src-first;
        let d=if first==0{0}else if second==0{dest}else{split.unwrap_or_else(||(u64::from(dest)*u64::from(first)/u64::from(src))as u32).clamp(1,dest.saturating_sub(1).max(1))};
        group(&slices[..3],0,d,&mut out);group(&slices[3..],first,dest-d,&mut out);
    }
    out
}
impl Background{
    pub fn render(&self,width:u32,height:u32,split_x:Option<u32>,split_y:Option<u32>)->Result<Raster,String>{
        if width==0||height==0||width.checked_mul(height).is_none_or(|n|n>MAX_PIXELS){return Err("皮肤目标尺寸无效".into());}
        let x=axis_map(self.raster.width,width,&self.slices_x,split_x);
        let y=axis_map(self.raster.height,height,&self.slices_y,split_y);
        let mut rgba=Vec::with_capacity(width as usize*height as usize*4);
        for sy in y{
            for sx in &x{
                let offset=(sy as usize*self.raster.width as usize+*sx as usize)*4;
                let mut pixel=[0;4];pixel.copy_from_slice(&self.raster.rgba[offset..offset+4]);
                if !self.alpha{pixel[3]=255;}
                rgba.extend_from_slice(&pixel);
            }
        }
        Raster::from_rgba(width,height,rgba)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn dib_reads_bottom_up_bgra_and_preserves_alpha(){
        let mut dib=vec![0u8;40];dib[..4].copy_from_slice(&40u32.to_le_bytes());dib[4..8].copy_from_slice(&1u32.to_le_bytes());dib[8..12].copy_from_slice(&2u32.to_le_bytes());dib[12..14].copy_from_slice(&1u16.to_le_bytes());dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&[30,20,10,200,3,2,1,100]);
        let r=decode_dib(&dib).unwrap();assert_eq!(r.rgba,[1,2,3,100,10,20,30,200]);
        assert!(decode_dib(&dib[..43]).is_err());
    }
    #[test]fn fixed_edges_and_two_columns_survive_resize(){
        assert_eq!(axis_map(3,5,&[1,1,1],None),[0,1,1,1,2]);
        assert_eq!(axis_map(6,10,&[1,1,1,1,1,1],Some(4)),[0,1,1,2,3,4,4,4,4,5]);
    }
    #[test]fn mask_weights_keep_alpha_and_existing_unmasked_color(){
        let mut r=Raster::solid(1,1,[10,20,30,120]).unwrap();
        let m=Raster::solid(1,1,[255,0,0,255]).unwrap();
        r.tint(&m,[[100,110,120,255],[0,0,0,255],[0;4]]).unwrap();
        assert_eq!(r.rgba,[100,110,120,120]);
        r.tint(&Raster::solid(1,1,[0,0,0,255]).unwrap(),[[0;4];3]).unwrap();
        assert_eq!(r.rgba,[100,110,120,120]);
    }
}
