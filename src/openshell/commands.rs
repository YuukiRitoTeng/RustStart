//! Source-driven standard command routing. UI, Shell execution and system
//! availability are handled outside this platform-independent model.
use super::custom_menu::MenuItem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerCommand { Lock, Sleep, Hibernate, LogOff, Restart, Shutdown, RestartNoUpdate, ShutdownNoUpdate, SwitchUser, Disconnect, MonitorOff, ShutdownDialog }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Programs, Apps, Search, RecentPrograms, Settings, Submenu,
    Folder(Vec<String>), Shell(String), Command(String), RunDialog,
    Power(PowerCommand), WindowsSecurity, Help, Unavailable(&'static str),
}
pub fn resolve(item: &MenuItem) -> MenuAction {
    if let Some(command) = item.command.as_deref() {
        let c = command.to_ascii_lowercase();
        let action = match c.as_str() {
            "programs" => Some(MenuAction::Programs),
            "apps" => Some(MenuAction::Apps),
            "search_box" | "search_files" => Some(MenuAction::Search),
            "recent_programs" => Some(MenuAction::RecentPrograms),
            "settings" | "search" => Some(MenuAction::Submenu),
            "menu_settings" => Some(MenuAction::Settings),
            "help" => Some(MenuAction::Help),
            "run" => Some(MenuAction::RunDialog),
            "lock" => Some(MenuAction::Power(PowerCommand::Lock)),
            "sleep" => Some(MenuAction::Power(PowerCommand::Sleep)),
            "hibernate" => Some(MenuAction::Power(PowerCommand::Hibernate)),
            "logoff" => Some(MenuAction::Power(PowerCommand::LogOff)),
            "restart" => Some(MenuAction::Power(PowerCommand::Restart)),
            "restart_noupdate" => Some(MenuAction::Power(PowerCommand::RestartNoUpdate)),
            "shutdown" => Some(MenuAction::Power(PowerCommand::Shutdown)),
            "shutdown_noupdate" => Some(MenuAction::Power(PowerCommand::ShutdownNoUpdate)),
            "switch_user" => Some(MenuAction::Power(PowerCommand::SwitchUser)),
            "disconnect" => Some(MenuAction::Power(PowerCommand::Disconnect)),
            "monitor_off" => Some(MenuAction::Power(PowerCommand::MonitorOff)),
            "shutdown_box" => Some(MenuAction::Power(PowerCommand::ShutdownDialog)),
            "undock" => Some(MenuAction::Unavailable("Windows 11 不提供旧式停靠站弹出命令")),
            "windows_security" => Some(MenuAction::WindowsSecurity),
            "homegroup" => Some(MenuAction::Unavailable("家庭组已从 Windows 11 移除")),
            "games" => Some(MenuAction::Unavailable("旧版游戏资源管理器已移除")),
            "search_people" => Some(MenuAction::Unavailable("旧式人员搜索对话框已移除")),
            "search_printer" => Some(MenuAction::Shell("ms-settings:printers".into())),
            "search_computers" => Some(MenuAction::Folder(vec!["FOLDERID_NetworkFolder".into()])),
            "pc_settings" => Some(MenuAction::Shell("ms-settings:".into())),
            "taskbar_settings" => Some(MenuAction::Shell("ms-settings:taskbar".into())),
            "programs_features" => Some(MenuAction::Shell("appwiz.cpl".into())),
            "devices" => Some(MenuAction::Shell("ms-settings:bluetooth".into())),
            "defaults" => Some(MenuAction::Shell("ms-settings:defaultapps".into())),
            _ => None,
        };
        if let Some(a) = action { return a; }
    }
    if let Some(link) = &item.link { return MenuAction::Shell(link.clone()); }
    if let Some(standard) = &item.standard {
        if !standard.folders.is_empty() { return MenuAction::Folder(standard.folders.clone()); }
    }
    if let Some(command) = &item.command { return MenuAction::Command(command.clone()); }
    MenuAction::Submenu
}
/// Source SettingsUI.cpp SHUTDOWN_TYPE enumeration.
pub fn shutdown_button(mode:i64)->Option<PowerCommand>{
    use PowerCommand::*;
    Some(match mode{
        1=>Shutdown,2=>Restart,3=>LogOff,4=>Sleep,5=>Hibernate,6=>Lock,7=>SwitchUser,8=>ShutdownDialog,_=>return None,
    })
}
pub fn command_label(command: &str) -> &str {
    match command {
        "programs"=>"全部程序","apps"=>"应用","favorites"=>"收藏夹","computer"=>"此电脑",
        "recent_documents"=>"最近文档","settings"=>"设置","search"=>"搜索","help"=>"帮助",
        "run"=>"运行","logoff"=>"注销","undock"=>"弹出停靠站","monitor_off"=>"关闭显示器",
        "disconnect"=>"断开连接","shutdown_box"=>"电源","user_files"=>"个人文件",
        "user_documents"=>"文档","user_pictures"=>"图片","control_panel"=>"控制面板",
        "pc_settings"=>"Windows 设置","windows_security"=>"Windows 安全",
        "network_connections"=>"网络连接","printers"=>"打印机","taskbar_settings"=>"任务栏设置",
        "programs_features"=>"程序和功能","menu_settings"=>"RustStart 设置",
        "search_files"=>"搜索文件","search_printer"=>"查找打印机","search_computers"=>"查找计算机",
        "search_people"=>"查找人员","sleep"=>"睡眠","hibernate"=>"休眠","restart"=>"重启",
        "restart_noupdate"=>"重启（不安装更新）","shutdown"=>"关机",
        "shutdown_noupdate"=>"关机（不安装更新）","switch_user"=>"切换用户","lock"=>"锁定",
        "recent_programs"=>"最近使用","search_box"=>"搜索","fonts"=>"字体","desktop"=>"桌面",
        "admin"=>"管理工具","startup"=>"启动","user_music"=>"音乐","user_videos"=>"视频",
        "downloads"=>"下载","games"=>"游戏","links"=>"链接","libraries"=>"库",
        "lib_documents"=>"文档库","lib_music"=>"音乐库","lib_pictures"=>"图片库",
        "lib_videos"=>"视频库","lib_tv"=>"录制的电视","homegroup"=>"家庭组","network"=>"网络",
        "devices"=>"设备","defaults"=>"默认应用",
        _=>command,
    }
}
pub fn item_label(item: &MenuItem) -> String {
    item.label.as_deref().filter(|v| !v.starts_with('$')).map(str::to_owned)
        .or_else(|| item.command.as_deref().map(command_label).map(str::to_owned))
        .or_else(|| item.link.clone()).unwrap_or_else(|| item.name.clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::openshell::{catalog,custom_menu::{parse_menu,MenuOptions,MenuStyle}};
    #[test]
    fn source_shutdown_setting_maps_each_primary_action(){
        use PowerCommand::*;
        assert_eq!((0..=9).map(shutdown_button).collect::<Vec<_>>(),[None,Some(Shutdown),Some(Restart),Some(LogOff),Some(Sleep),Some(Hibernate),Some(Lock),Some(SwitchUser),Some(ShutdownDialog),None]);
    }
    #[test]
    fn all_standard_commands_resolve_explicitly() {
        for row in catalog::standard_commands() {
            let text=format!("Items=Sample\nSample.Command={}",row.command);
            let layout=parse_menu(MenuStyle::Classic1,&text,MenuOptions::default());
            let action=resolve(&layout.items[0]);
            assert!(!matches!(action,MenuAction::Command(_)), "unmapped {}",row.command);
        }
    }
    #[test]
    fn custom_menu_keeps_raw_command_or_link() {
        let layout=parse_menu(MenuStyle::Classic1,"Items=X,Y\nX.Command=notepad.exe\nY.Link=Label | C:\\a",MenuOptions::default());
        assert_eq!(resolve(&layout.items[0]),MenuAction::Command("notepad.exe".into()));
        assert_eq!(resolve(&layout.items[1]),MenuAction::Shell("C:\\a".into()));
    }
}
