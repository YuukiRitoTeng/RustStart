//! Load user-installed Open-Shell .skin/.skin7 resources as DATA only.
//! GPUI consumes text and image resources; no skin DLL code executes.
use crate::shell_port::wide;
use ruststart::openshell::{skin::{self,Theme},skin_bitmap::{Background,Raster,decode_dib},settings_text::{SettingsText,tokens},runtime_settings::RuntimeSettings,custom_menu::MenuStyle};
use std::{fs,path::{Path,PathBuf},sync::Arc};
use gpui_kit::{RenderImage,Window};
use windows::{core::{PCSTR,PCWSTR,w},Win32::{Foundation::{HMODULE,FreeLibrary},Globalization::{MultiByteToWideChar,CP_ACP,MULTI_BYTE_TO_WIDE_CHAR_FLAGS},System::LibraryLoader::*}};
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
// Read-only color resolution, using the same three uxtheme ordinal
// functions as the reference SkinManager. All three must exist; otherwise
// the user skin's literal fallback chain remains effective.
type Preference=unsafe extern "system" fn(bool,bool)->i32;
type ImmersiveColor=unsafe extern "system" fn(u32,u32,bool,u32)->u32;
type ImmersiveType=unsafe extern "system" fn(PCWSTR)->i32;
struct Palette{_module:Resource,set:u32,color:ImmersiveColor,kind:ImmersiveType}
impl Palette{
    fn current()->Option<Self>{
        let module=Resource(unsafe{LoadLibraryExW(w!("uxtheme.dll"),None,LOAD_LIBRARY_SEARCH_SYSTEM32)}.ok()?);
        let ordinal=|n:usize|unsafe{GetProcAddress(module.0,PCSTR(n as *const u8))};
        // SAFETY: source Open-Shell v4.4.198 specifies these exact signatures
        // for uxtheme on Windows 8+; the loaded module remains owned by Palette.
        let (pref,color,kind):(Preference,ImmersiveColor,ImmersiveType)=unsafe{
            (std::mem::transmute(ordinal(98)?),std::mem::transmute(ordinal(95)?),std::mem::transmute(ordinal(96)?))
        };
        let set=unsafe{pref(false,false)};
        if set<0{return None;}
        Some(Self{_module:module,set:set as u32,color,kind})
    }
    fn lookup(&self,name:&str)->Option<u32>{
        let name=if name.starts_with("Immersive"){name.to_owned()}else{format!("Immersive{name}")};
        let wide=wide(&name);let kind=unsafe{(self.kind)(PCWSTR(wide.as_ptr()))};
        if kind<0{return None;}
        Some(swap_color(unsafe{(self.color)(self.set,kind as u32,true,0)}))
    }
}
fn swap_color(bgr:u32)->u32{((bgr&255)<<16)|(bgr&0xff00)|((bgr>>16)&255)}
fn system_color(name:&str)->Option<u32>{
    use windows::Win32::Graphics::Gdi::{GetSysColor,SYS_COLOR_INDEX};
    let value=match name.strip_prefix("System")?{
        "Scrollbar"=>0,"Background"=>1,"ActiveCaption"=>2,"InactiveCaption"=>3,"Menu"=>4,"Window"=>5,
        "WindowFrame"=>6,"MenuText"=>7,"WindowText"=>8,"CaptionText"=>9,"ActiveBorder"=>10,"InactiveBorder"=>11,
        "AppWorkspace"=>12,"Highlight"=>13,"HighlightText"=>14,"BtnFace"=>15,"BtnShadow"=>16,"GrayText"=>17,
        "BtnText"=>18,"InactiveCaptionText"=>19,"BtnHighlight"=>20,"3DDKShadow"=>21,"3DLight"=>22,"InfoText"=>23,
        "InfoBK"=>24,"HotLight"=>26,"GradientActiveCaption"=>27,"GradientInactiveCaption"=>28,"MenuHilight"=>29,
        "MenuBar"=>30,_=>return None,
    };
    Some(swap_color(unsafe{GetSysColor(SYS_COLOR_INDEX(value))}))
}
pub fn keys(style:MenuStyle)->(&'static str,&'static str,&'static str){
    match style{MenuStyle::Classic1=>("SkinC1","SkinVariationC1","SkinOptionsC1"),MenuStyle::Classic2=>("SkinC2","SkinVariationC2","SkinOptionsC2"),MenuStyle::Win7=>("SkinW7","SkinVariationW7","SkinOptionsW7")}
}
pub fn load(settings:&RuntimeSettings,window_dpi:u32)->Result<Theme,String>{
    load_variant(settings,window_dpi,keys(settings.style()),settings.style()==MenuStyle::Win7)
}
pub fn programs_skin(settings:&RuntimeSettings,window_dpi:u32)->Result<Option<Theme>,String>{
    if settings.text("SkinA").is_none_or(|s|s.trim().is_empty()){return Ok(None);}
    load_variant(settings,window_dpi,("SkinA","SkinVariationA","SkinOptionsA"),false).map(Some)
}
fn load_variant(settings:&RuntimeSettings,window_dpi:u32,skin_keys:(&str,&str,&str),win7:bool)->Result<Theme,String>{
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics,SM_DIGITIZER};
    let system_touch=settings.boolean("EnableTouch",true)&&(unsafe{GetSystemMetrics(SM_DIGITIZER)}&1!=0);
    let default_theme=||Theme{touch:system_touch,..Default::default()};
    let (name,variation,options)=skin_keys;
    let name=settings.text(name).unwrap_or_default();
    let name=name.trim();
    if name.is_empty(){return Ok(default_theme());}
    let dir=ruststart::config_dir().map_err(|e|e.to_string())?.join("Skins");
    let variation=settings.text(variation).unwrap_or_default();
    let options=settings.text(options).unwrap_or_default();
    let raw=PathBuf::from(name);
    let path=if raw.is_absolute(){raw}else{
        let path=dir.join(&raw);
        if path.extension().is_some(){path}else{path.with_extension(if win7{"skin7"}else{"skin"})}
    };
    // The native Open-Shell built-in binary skins are not bundled. The
    // independent GPUI theme remains usable if users have not installed one.
    if !path.exists()&&name=="Windows Aero"{return Ok(default_theme());}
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
    let dpi=settings.integer("OverrideDPI",0);
    let dpi=if dpi>0{dpi.clamp(96,480)as u32}else{window_dpi};
    let touch=SettingsText::parse(&body).find("ForceTouch")==Some("1")||system_touch;
    let flags=skin::environment_flags(dpi,touch,settings.integer("SearchBox",1)!=0,skin_keys.0!="SkinA"&&settings.style()!=MenuStyle::Classic1);
    let evaluated=skin::evaluate(&body,&options,&flags);
    let palette=(body.contains('$')||options.contains('$')).then(Palette::current).flatten();
    let lookup=|name:&str|system_color(name).or_else(||palette.as_ref()?.lookup(name));
    let mut theme=skin::theme_from_settings_with(&evaluated.settings,&lookup);
    theme.touch=touch;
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
    theme.main_bitmap=background(&values,"Main_bitmap","Main_background","Main_opacity",theme.main,&load_bitmap,&lookup)?;
    theme.search_bitmap=background(&values,"Main_bitmap_search","Main_background","Main_opacity",theme.main,&load_bitmap,&lookup)?;
    theme.jump_bitmap=background(&values,"Main_bitmap_jump","Main_background","Main_opacity",theme.main,&load_bitmap,&lookup)?;
    theme.submenu_bitmap=background(&values,"Submenu_bitmap","Submenu_background","Submenu_opacity",theme.submenu,&load_bitmap,&lookup)?;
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
fn color(value:&str,lookup:&impl Fn(&str)->Option<u32>)->Option<[u8;4]>{
    if value.starts_with('$'){
        let rgb=skin::resolve_color(value,lookup)?;
        return Some([(rgb>>16)as u8,(rgb>>8)as u8,rgb as u8,255]);
    }
    let hex=value.trim().strip_prefix('#')?;
    let number=u32::from_str_radix(hex,16).ok()?;
    if !matches!(hex.len(),6|8){return None;}
    Some([(number>>16)as u8,(number>>8)as u8,number as u8,if hex.len()==8{(number>>24)as u8}else{255}])
}
fn background(settings:&SettingsText,name:&str,base:&str,opacity:&str,fallback:u32,load:&impl Fn(&str)->Result<Raster,String>,lookup:&impl Fn(&str)->Option<u32>)->Result<Option<Background>,String>{
    let first=|key:&str|settings.find(key).and_then(|value|tokens(value,", \t").into_iter().next());
    let value=first(name).unwrap_or_default();
    let mask=first(&format!("{name}_mask")).unwrap_or_default();
    let is_bitmap=|value:&str|value.strip_prefix('@').is_some_and(|id|id.parse::<usize>().is_ok())||value.parse::<u16>().is_ok_and(|id|id!=0);
    let mut raster=if is_bitmap(&value){Some(load(&value)?)}else{None};
    let mask_raster=if is_bitmap(&mask){Some(load(&mask)?)}else if let (Some(c),Some(r))=(color(&mask,lookup),&raster){Some(Raster::solid(r.width,r.height,c)?)}else{None};
    if raster.is_none()&&mask_raster.is_none(){return Ok(None);}
    let rgb=[(fallback>>16)as u8,(fallback>>8)as u8,fallback as u8,255];
    if let Some(mask)=&mask_raster{
        if raster.is_none(){
            let mut solid=Raster::solid(mask.width,mask.height,color(&value,lookup).or_else(||first(base).as_deref().and_then(|s|color(s,lookup))).unwrap_or(rgb))?;
            solid.copy_alpha(mask);raster=Some(solid);
        }
        let tint=|i,default|first(&format!("{name}_tint{i}")).as_deref().and_then(|s|color(s,lookup)).unwrap_or(default);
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

#[cfg(test)]
mod tests{
    use super::*;
    use ruststart::openshell::runtime_settings::SettingValue;
    #[test]
    fn native_skin_loads_variant_custom_png_and_monitor_conditions(){
        let directory=std::env::temp_dir().join(format!("RustStart-skin-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&directory).unwrap();
        struct Temp(PathBuf);impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _temp=Temp(directory.clone());
        let path=directory.join("test.txt");
        fs::write(&path,"Variation1=1, Light\nVariation2=2, Dark\nOPTION_IMAGE PHOTO=Custom,0\nMain_background=#112233\n[FALSE]\nMain_background=#ffffff").unwrap();
        fs::write(directory.join("2.txt"),"Main_background=$SystemMenu|#445566\nMain_bitmap=@PHOTO@\nMain_bitmap_slices_X=1,0,1\nMain_bitmap_slices_Y=1,0,1\nMain_opacity=alpha\n[144_DPI]\nMain_text_color=#445566").unwrap();
        image::RgbaImage::from_pixel(2,2,image::Rgba([7,8,9,126])).save(directory.join("photo.png")).unwrap();
        let mut settings=RuntimeSettings::default();
        for (name,value) in [("SkinW7",path.to_string_lossy().into_owned()),("SkinVariationW7","Dark".into()),("SkinOptionsW7","PHOTO=photo.png".into())]{
            settings.set(name,SettingValue::Text(value)).unwrap();
        }
        let theme=load(&settings,144).unwrap();
        assert_eq!(theme.main,system_color("SystemMenu").unwrap());
        assert_eq!(theme.text,0x445566);
        let background=theme.main_bitmap.unwrap();
        assert!(background.alpha);
        assert_eq!(background.slices_x,[1,0,1]);
        assert_eq!(&background.raster.rgba[..4],[7,8,9,126]);
        assert_eq!(background.render(4,4,None,None).unwrap().rgba.len(),64);
    }
    #[test]
    fn native_color_chain_can_resolve_system_value_or_hex(){
        assert!(system_color("SystemMenu").is_some());
        assert_eq!(skin::resolve_color("$Invalid|#123456",&system_color),Some(0xff123456));
    }
}
