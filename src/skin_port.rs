//! Load user-installed Open-Shell .skin/.skin7 resources as DATA only.
//! GPUI consumes text and image resources; no skin DLL code executes.
use crate::shell_port::wide;
use ruststart::openshell::{skin::{self,Theme},skin_bitmap::{Background,Raster,decode_dib},settings_text::{SettingsText,tokens},runtime_settings::RuntimeSettings,custom_menu::MenuStyle};
use std::{fs,path::{Path,PathBuf},sync::Arc};
use gpui_kit::{RenderImage,Window};
use windows::{core::{PCWSTR,w},Win32::{Foundation::{HMODULE,FreeLibrary},Globalization::{MultiByteToWideChar,CP_ACP,MULTI_BYTE_TO_WIDE_CHAR_FLAGS},System::LibraryLoader::*}};
fn decode(bytes:&[u8])->Result<String,String>{
    if let Some(bytes)=bytes.strip_prefix(&[0xff,0xfe]){
        if bytes.len()%2!=0{return Err("皮肤 UTF-16 格式错误".into());}
        return String::from_utf16(&bytes.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect::<Vec<_>>()).map(|s|s.trim_end_matches('\0').to_owned()).map_err(|e|e.to_string());
    }
    let bytes=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes);
    if let Ok(s)=std::str::from_utf8(bytes){return Ok(s.trim_end_matches('\0').to_owned());}
    let flags=MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    let len=unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,None)};
    if len<=0{return Err("无法解码皮肤文本".into());}
    let mut data=vec![0u16;len as usize];
    if unsafe{MultiByteToWideChar(CP_ACP,flags,bytes,Some(&mut data))}<=0{return Err("无法解码皮肤文本".into());}
    Ok(String::from_utf16_lossy(&data).trim_end_matches('\0').to_owned())
}
struct Resource(HMODULE);
impl Drop for Resource{fn drop(&mut self){unsafe{let _=FreeLibrary(self.0);}}}
impl Resource{
    fn load(path:&Path)->Result<Self,String>{
        let path=path.canonicalize().map_err(|e|e.to_string())?;
        let flags=LOAD_LIBRARY_AS_DATAFILE|LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        unsafe{LoadLibraryExW(PCWSTR(wide(&path.to_string_lossy()).as_ptr()),None,flags)}.map(Self).map_err(|e|e.to_string())
    }
    fn bytes(&self,id:u16,kind:PCWSTR,limit:usize)->Result<Vec<u8>,String>{
        let info=unsafe{FindResourceW(Some(self.0),PCWSTR(usize::from(id)as*const u16),kind)};
        if info.0.is_null(){return Err(format!("皮肤资源 {id} 不存在"));}
        let size=unsafe{SizeofResource(Some(self.0),info)}as usize;
        if size==0||size>limit{return Err("皮肤资源大小无效".into());}
        let handle=unsafe{LoadResource(Some(self.0),info)}.map_err(|e|e.to_string())?;
        let data=unsafe{LockResource(handle)};
        if data.is_null(){return Err("无法读取皮肤文本".into());}
        Ok(unsafe{std::slice::from_raw_parts(data.cast::<u8>(),size)}.to_vec())
    }
    fn text(&self,id:u16)->Result<String,String>{decode(&self.bytes(id,w!("SKIN"),4*1024*1024)?)}
    fn bitmap(&self,id:u16)->Result<Raster,String>{
        if let Ok(data)=self.bytes(id,PCWSTR(2usize as *const u16),20*1024*1024){return decode_dib(&data);}
        decode_png(&self.bytes(id,w!("IMAGE"),20*1024*1024)?)
    }
}
pub fn keys(style:MenuStyle)->(&'static str,&'static str,&'static str){
    match style{MenuStyle::Classic1=>("SkinC1","SkinVariationC1","SkinOptionsC1"),MenuStyle::Classic2=>("SkinC2","SkinVariationC2","SkinOptionsC2"),MenuStyle::Win7=>("SkinW7","SkinVariationW7","SkinOptionsW7")}
}
pub fn load(settings:&RuntimeSettings)->Result<Theme,String>{
    let (name,variation,options)=keys(settings.style());
    let name=settings.text(name).unwrap_or_default();
    let name=name.trim();
    if name.is_empty(){return Ok(Theme::default());}
    let dir=ruststart::config_dir().map_err(|e|e.to_string())?.join("Skins");
    let variation=settings.text(variation).unwrap_or_default();
    let options=settings.text(options).unwrap_or_default();
    let raw=PathBuf::from(name);
    let path=if raw.is_absolute(){raw}else{
        let path=dir.join(&raw);
        if path.extension().is_some(){path}else{path.with_extension(if settings.style()==MenuStyle::Win7{"skin7"}else{"skin"})}
    };
    // The native Open-Shell built-in binary skins are not bundled. The
    // independent GPUI theme remains usable if users have not installed one.
    if !path.exists()&&name=="Windows Aero"{return Ok(Theme::default());}
    let mut body;
    let resource;
    if path.extension().is_some_and(|s|s.eq_ignore_ascii_case("txt")){
        resource=None;
        body=decode(&fs::read(&path).map_err(|e|e.to_string())?)?;
        if let Some(id)=skin::variation_id(&body,&variation).filter(|id|*id>1){
            let file=path.with_file_name(format!("{id}.txt"));
            let extra=decode(&fs::read(file).map_err(|e|e.to_string())?)?;
            body.push_str("\n[TRUE]\n");body.push_str(&extra);
        }
    }else{
        if !path.extension().is_some_and(|s|s.eq_ignore_ascii_case("skin")||s.eq_ignore_ascii_case("skin7")){return Err("仅支持 .skin、.skin7 和文本皮肤".into());}
        resource=Some(Resource::load(&path)?);
        let loaded=resource.as_ref().unwrap();
        body=loaded.text(1)?;
        if let Some(id)=skin::variation_id(&body,&variation).filter(|id|*id>1){
            let extra=loaded.text(id)?;body.push_str("\n[TRUE]\n");body.push_str(&extra);
        }
    }
    let mut flags=Vec::new();
    if settings.style()==MenuStyle::Classic2{flags.push("TWO_COLUMNS");}
    if settings.integer("SearchBox",1)!=0{flags.push("SEARCHBOX");}
    let evaluated=skin::evaluate(&body,&options,&flags);
    let mut theme=skin::theme_from_settings(&evaluated.settings);
    let values=evaluated.settings;
    let load_bitmap=|value:&str|{
        if let Some(index)=value.strip_prefix('@'){
            let index=index.parse::<usize>().map_err(|e|e.to_string())?;
            let file=evaluated.images.get(index).ok_or("不存在的皮肤图片选项")?;
            let mut file=PathBuf::from(crate::shell_port::expand_environment(file)?);
            if file.is_relative(){file=path.parent().unwrap_or(Path::new(".")).join(file);}
            let bytes=read_image(&file)?;
            return if bytes.starts_with(b"BM"){decode_dib(&bytes)}else{decode_png(&bytes)};
        }
        let id=value.parse::<u16>().map_err(|e|e.to_string())?;
        match &resource{
            Some(resource)=>resource.bitmap(id),
            None=>{
                let bmp=path.with_file_name(format!("{id}.bmp"));
                if bmp.exists(){decode_dib(&read_image(&bmp)?)}else{decode_png(&read_image(&path.with_file_name(format!("{id}.png")))?)}
            }
        }
    };
    theme.main_bitmap=background(&values,"Main_bitmap","Main_background","Main_opacity",theme.main,&load_bitmap)?;
    theme.search_bitmap=background(&values,"Main_bitmap_search","Main_background","Main_opacity",theme.main,&load_bitmap)?;
    theme.jump_bitmap=background(&values,"Main_bitmap_jump","Main_background","Main_opacity",theme.main,&load_bitmap)?;
    theme.submenu_bitmap=background(&values,"Submenu_bitmap","Submenu_background","Submenu_opacity",theme.submenu,&load_bitmap)?;
    Ok(theme)
}
fn read_image(path:&Path)->Result<Vec<u8>,String>{
    if fs::metadata(path).map_err(|e|e.to_string())?.len()>20*1024*1024{return Err("皮肤图像文件过大".into());}
    fs::read(path).map_err(|e|e.to_string())
}
fn decode_png(bytes:&[u8])->Result<Raster,String>{
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n")||bytes.len()<24{return Err("皮肤 IMAGE 资源不是 PNG".into());}
    let width=u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height=u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width==0||height==0||width.checked_mul(height).is_none_or(|n|n>4_194_304){return Err("皮肤 PNG 尺寸无效".into());}
    let image=image::load_from_memory_with_format(bytes,image::ImageFormat::Png).map_err(|e|e.to_string())?.into_rgba8();
    Raster::from_rgba(image.width(),image.height(),image.into_raw())
}
fn color(value:&str)->Option<[u8;4]>{
    let hex=value.trim().strip_prefix('#')?;
    let number=u32::from_str_radix(hex,16).ok()?;
    if !matches!(hex.len(),6|8){return None;}
    Some([(number>>16)as u8,(number>>8)as u8,number as u8,if hex.len()==8{(number>>24)as u8}else{255}])
}
fn background(settings:&SettingsText,name:&str,base:&str,opacity:&str,fallback:u32,load:&impl Fn(&str)->Result<Raster,String>)->Result<Option<Background>,String>{
    let first=|key:&str|settings.find(key).and_then(|value|tokens(value,", \t").into_iter().next());
    let value=first(name).unwrap_or_default();
    let mask=first(&format!("{name}_mask")).unwrap_or_default();
    let is_bitmap=|value:&str|value.strip_prefix('@').is_some_and(|id|id.parse::<usize>().is_ok())||value.parse::<u16>().is_ok_and(|id|id!=0);
    let mut raster=if is_bitmap(&value){Some(load(&value)?)}else{None};
    let mask_raster=if is_bitmap(&mask){Some(load(&mask)?)}else if let (Some(c),Some(r))=(color(&mask),&raster){Some(Raster::solid(r.width,r.height,c)?)}else{None};
    if raster.is_none()&&mask_raster.is_none(){return Ok(None);}
    let rgb=[(fallback>>16)as u8,(fallback>>8)as u8,fallback as u8,255];
    if let Some(mask)=&mask_raster{
        if raster.is_none(){
            let mut solid=Raster::solid(mask.width,mask.height,color(&value).or_else(||first(base).as_deref().and_then(color)).unwrap_or(rgb))?;
            solid.copy_alpha(mask);raster=Some(solid);
        }
        let tint=|i,default|first(&format!("{name}_tint{i}")).as_deref().and_then(color).unwrap_or(default);
        raster.as_mut().unwrap().tint(mask,[tint(1,[0,120,215,255]),tint(2,rgb),tint(3,[0;4])])?;
    }
    let slices=|axis|first(&format!("{name}_slices_{axis}")).map_or_else(Vec::new, |_|settings.find(&format!("{name}_slices_{axis}")).map_or_else(Vec::new,|s|tokens(s,", \t").into_iter().map(|v|v.parse::<u32>()).collect::<Result<Vec<_>,_>>().unwrap_or_default()));
    Ok(raster.map(|raster|Background{
        raster:Arc::new(raster),slices_x:slices("X"),slices_y:slices("Y"),
        alpha:settings.find(opacity).is_some_and(|s|!s.eq_ignore_ascii_case("solid")),
    }))
}
#[derive(Default)]
pub struct BitmapCache{
    cached:Option<(Arc<Raster>,[u32;3],Arc<RenderImage>)>,
}
impl BitmapCache{
    pub fn get(&mut self,background:Option<&Background>,window:&Window,secondary_width:Option<f32>)->Option<Arc<RenderImage>>{
        let background=background?;
        let scale=window.scale_factor();
        let size=window.bounds().size;
        let width=(f32::from(size.width)*scale).round()as u32;
        let height=(f32::from(size.height)*scale).round()as u32;
        let split=secondary_width.map(|w|width.saturating_sub((w*scale).round()as u32));
        let key=[width,height,split.unwrap_or(0)];
        if let Some((source,k,image))=&self.cached{
            if Arc::ptr_eq(source,&background.raster)&&*k==key{return Some(image.clone());}
        }
        let mut bitmap=background.render(width,height,split,None).ok()?;
        for p in bitmap.rgba.chunks_exact_mut(4){p.swap(0,2);}
        let pixels=image::RgbaImage::from_raw(width,height,bitmap.rgba)?;
        let image=Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        self.cached=Some((background.raster.clone(),key,image.clone()));
        Some(image)
    }
}
