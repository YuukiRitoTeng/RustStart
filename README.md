# RustStart

面向 Windows 11 的原生 Rust + GPUI 开始菜单替代项目。不是任务栏替代品，也不是仅能通过输入文字操作的启动器。

**开发状态：按 Open-Shell v4.4.198 源码重新移植，尚未完成。**

重写分支的真实源码对应、功能验收与实现进度见 [Open-Shell 源码移植基线](docs/open-shell-port.md)。当前分支已有新 GPUI 菜单及真实 Shell 适配，仍在对照功能与验证；下方旧版 0.1.0 仅是回退记录，不代表新移植完成。

## 旧实验版本记录（不是新移植实现）

- 使用 GPUI Kit 的原生界面、搜索输入框、图标卡片、固定应用、全部应用、最近启动、系统电源操作。
- 使用 Windows Shell AppsFolder 枚举应用（包括支持的打包应用），失败时回退至用户与系统开始菜单快捷方式。
- 通过 Shell 获取应用图标并保存到本地缓存；不在每一帧进行 Shell 查询。
- 固定项、顺序、最近启动持久化；首次启动以目录前 12 个应用初始化固定项。
- 文件名搜索：后台枚举用户常用的六个文件目录，最多 25,000 项、深度 10。此为预览实现，不是原生 Windows Search 的完整替代。
- 常用设置 URI、应用运行、尝试以管理员身份启动、电源操作前确认。
- 默认不安装、不自启动、不修改系统注册表或 Explorer。普通启动仍为独立窗口预览，不接管任何输入。
- `--replace-start` 实验模式使用独立输入钩子，仅接管可确认的 Win 单键短按与原生开始按钮左键点击；退出即解绑。其他快捷键必须继续通过真实桌面回归。

## 构建

Windows 11（x64，MSVC Rust 工具链和 Visual Studio C++ Build Tools）。

```powershell
rustup update stable
cargo test --lib
cargo check --all-targets
cargo run
```

源代码当前未在真实桌面完成验收。Actions 通过仅代表自动化编译和核心逻辑测试通过，不代表已经替换原生菜单。不要将初版安装成登录自启或使用任何强制系统替换脚本。

### 接管试用（仅在编译成功后，非默认）

```powershell
.\ruststart.exe --replace-start
```

“退出”关闭应用并同步禁用钩子；若窗口无法重新打开，可通过任务管理器结束 RustStart，或运行 `Stop-Process -Name ruststart`。没有系统注册表或任务栏改动需要恢复。

[输入接管与回归验证](docs/start-integration.md)

## 设计边界

- 不替换 `explorer.exe`、任务栏、桌面、系统托盘；不删除或禁用原生开始菜单进程。
- 接管只限开始菜单触发，必须保留 `Win+E`、`Win+R`、`Win+Shift+S`、`Win+Tab`、`Win+X` 等其他快捷键。
- 用户正常打开菜单时直接看到应用，而非必须搜索。正常点击图标启动；固定、搜索、全部应用、电源都从同一菜单可达。
- 按照 [完整功能验收表](docs/acceptance.md) 推进；完整验收前不发布正式替代版本。

## 参考设计（暂未直接引入这些项目的代码）

- [Open-Shell](https://github.com/Open-Shell/Open-Shell-Menu)：开始菜单行为、Shell 集成、应用管理和搜索的参考基准（MIT）。
- [Argus](https://github.com/Ray-lea/Argus)：系统组件接管、权限、可恢复性以及 Rust GPUI 工程实践（AGPL-3.0-or-later）。
- [Arke](https://github.com/Koimsurai/Arke)：Windows Shell、原生图标及后台任务的工程实践（AGPL-3.0-only）。
- [OpenStart](https://github.com/Erzkanzler2k/OpenStart) / [Orbit Start](https://github.com/msh2050/orbit-start)：独立开始菜单触发与材质效果的技术参考。
- [GPUI Kit](https://github.com/longbridge/gpui-kit)：实际使用的原生 UI 依赖。

当前适配代码依据 Windows 公共 API 自行编写。直接引入第三方代码前须检查许可证、来源和归属声明；不将参考项目的 Star 数当成本项目成熟度。

### 开发分支命令（尚未通过完整桌面验收）

- `ruststart.exe --preview`：独立预览，不安装开始键或开始按钮钩子。
- `ruststart.exe --replace-start`：开发测试接管模式，由单实例互斥保护。
- `--open`、`--toggle`、`--settings`、`--reloadsettings`、`--exit`：向已运行实例发送固定命令。
- `--pin-file <文件路径>`：在独立固定目录或用户指定的开始菜单目录创建 Shell Link。
- `--register-pin-menu` / `--unregister-pin-menu`：当前用户资源管理器固定入口。
- `--enable-autostart` / `--disable-autostart`：当前用户登录自启。

这些入口不修改原生任务栏外观或 Explorer 进程。不要把开发分支或编译产物视为正式替代版。
