# Open-Shell → RustStart 源码移植基线

**状态：移植进行中，不能作为开始菜单的完整替代品发布。** 旧版
v0.1.0-preview.1 是可回退的实验记录，不是移植完成版本。

基准：[Open-Shell v4.4.198](https://github.com/Open-Shell/Open-Shell-Menu/releases/tag/v4.4.198)，
commit `b2070640ffbe047791de25f83063fb62bbc7d22f`。MIT 许可与原始来源见
[`reference/open-shell/`](../reference/open-shell/README.md)。原始 C++ 不作为运行时依赖，
所有运行时代码采用 Rust，界面采用 GPUI。保留功能行为，主菜单默认使用源项目的 Immersive / Immersive7 开源皮肤。

## 不变的范围

- 仅替换开始菜单。原生任务栏（位置、大小、按钮视觉、样式、托盘等）及原生 Explorer 保留。
- Open-Shell 原源码的任务栏自定义、替换开始按钮外观、ClassicExplorer、ClassicIE 不在本任务内；
  定义留档，提供只读声明接口 taskbar_declarations()，不含执行逻辑。
- 开始按钮作为触发入口仍需接管；保留原生右键、所有其他系统组合键、触屏以及多屏支持。
- 源项目中不再受当前 Windows 支持的能力，要根据系统能力判断禁用并解释；
  不允许直接从配置、菜单及验收表删除。不能借“兼容性”名义移除仍可实现的功能。
- 不向 Explorer 注入或修改其窗口。原项目 DLL 内的菜单调度、生命周期与输入语义保留，
  Explorer 内的实现机制替换为独立 Rust 进程；等效性必须实机验证。
- 禁止把源表存在、核心测试通过或构建成功表述为完成移植。

## 源码功能对照（以源码文件为单位）

| Open-Shell 源文件 | 对应工作 | 当前状态 |
|---|---|---|
| Lib/SettingsParser.cpp, StringUtils.cpp, FNVHash.cpp | INI/皮肤配置读取、文本/语言优先级、条件、树、哈希 | 已实现 Unicode 文本、查询、树、条件和宏的核心；Windows ACP 翻译文件解码、语言优先级及文字覆盖已接入，剩余资源适配待完成 |
| StartMenuDLL/CustomMenu.cpp, SettingsUI.cpp 默认菜单 | 3 种原始布局、命令、子菜单、列、控制标志、默认菜单数据 | 数据、核心解析、三种布局的 GPUI 接入、58 条命令路由；独立 GPUI 级联弹出子菜单已接入；已接入级联菜单 OPEN_UP/OPEN_UP_CHILDREN、SORT_ZA/SORT_ZA_CHILDREN、NOEXTENSIONS、SINGLE_EXPAND、TRACK_RECENT/NOTRACK_RECENT、文件夹 SORT_ONCE；GPUI 根菜单自定义多列及一级 INLINE、级联菜单多列与键盘跨列导航已接入；INLINE 的级联同排布局、其余控制标志及实际桌面验证待完成；原始菜单文本编辑器与结构化菜单列表已接入（含禁用 Win7 项目、添加标准命令、同级重排和移除；保留自定义字段；可在原始文本内编辑所有字段） |
| StartMenuDLL/SettingsUI.cpp, Lib/Settings.cpp, SettingsUIHelper.cpp | 全设置、默认/变更、依赖、锁定/组策略、备份导入导出、设置界面 | 369 条源声明完整保留；类型化默认值与独立持久化、部分设置 UI；兼容源项目 StartMenu XML 单选值、多行数据和导入/导出（隔离任务栏），源项目 Win7/经典共享设置链接已接入；原项目 SHRestricted 系统限制已接入；源项目 HKLM/HKCU 只读组策略（锁定值/默认/改变默认）及依赖表达式已接入；新增当前用户原 Open-Shell 注册表设置及 MRU 的显式只读迁移；其余选项行为、更旧版本迁移待完成；新增经典菜单显示/展开配置 |
| StartMenuDLL/ProgramsTree.cpp | 多来源、树展开、排序、自动排序、固定顺序、新应用、重命名 | 双来源合并、FNV 排序键、Shell 枚举、分层导航、固定项拖放排序与持久化已接入；新增数字排序、主菜单倒序/初次排序保留顺序、文件夹快捷方式展开及新应用识别；Win7 样式内嵌树、按需展开／折叠、打包应用入口及键盘父子导航已接入；新增多窗级联、悬停延时、工作区翻转定位与分层键盘返回；其余排序选项及真实桌面交互待验证 |
| StartMenuDLL/MenuContainer.cpp | 菜单生命周期、导航、子菜单、用户/电源、固定、最近/常用、菜单项排序、焦点、策略、RTL | 固定根目录、MRU、导航、电源确认及 UserAssist 常用程序排名已接入；本地删除／清空常用记录（不写系统 UserAssist）、数字访问键、最近项目排序；MFU 增加原源码目标可执行文件忽略列表；名称访问键（显式 &、重复键循环及 Alt 条件）已接入；完整 MFU 过滤、跳转列表访问键分派、全部生命周期、策略及原行为待补齐；方向、首尾、Enter 激活、右键入口、Escape 分级及 GPUI 焦点已接入，仍需桌面验证 |
| StartMenuDLL/ItemManager.cpp/.h, MetroLinkManager.cpp | Shell PIDL、图标缓存、应用模型 ID、打包应用、目录刷新、文件变更、新安装、后台加载 | 真实 Shell 枚举、应用模型 ID、图标缓存、后台目录加载；原生目录变更通知与去抖、快捷方式与目标时间/安装时间/UserAssist 新安装识别；打包应用日期受 Shell 属性可用性限制，新应用气泡和完整身份匹配待完成 |
| StartMenuDLL/SearchManager.cpp/.h | 应用、设置、命令、文件索引、结果排序、取消、后台缓存 | 程序匹配、按程序/现代设置/控制面板/文件分类、经典样式类别结果数与展开、Win7 按视图空间分配结果数、自定义提示、PATH 中的程序、控制面板枚举、现代设置 XML 清单和本地化、Windows Search 结构化条件/搜索文件夹和取消机制已接入（当前用户范围）；Win7 的分类预算为 GPUI 视图近似，按真实 Windows 库目录（IShellLibrary）对返回结果分组，并通过 SetScope 发起独立库查询；按原项目 HTTP 关联启动默认浏览器的互联网搜索及经典样式 SearchFilesCommand、驱动器/UNC/环境变量路径自动补全（Shell 枚举、通配符过滤与 Tab 补全）已接入；自动补全同目录枚举缓存及方向键更新搜索框而保留当前结果已接入；搜索连接器、内联结果及原始全索引 SQL、真实现代设置页面激活及名称/关键词准确性需验收 |
| StartMenuDLL/JumpLists.cpp/.h | 最近、常用、固定、任务、自定义分组，执行/移除/固定 | 移植原项目 Automatic/DestinationList 私有 IID/ABI、固定/最近/常用、自定义、任务、去重、移除、固定及 Shell 原始执行；不支持私有接口时回退公共接口。必须在 Windows 11 逐项实测，不宣称已兼容 |
| StartMenuDLL/DragDrop.cpp/.h | OLE/Shell 拖放、复制/移动/链接、插入顺序、子菜单展开 | GPUI 内部固定和排序、接收资源管理器文件/文件夹路径并创建 Shell Link；文件夹内明确选中的复制/移动通过 IFileOperation，创建快捷方式通过 Shell Link；级联文件夹内接收路径已接入；独立 STA 中真实 Shell IDataObject 向外复制/链接拖放已接入（右键后按住拖放入口）；根菜单应用项的 GPUI 拖动可交接真实 Shell 外部拖放，支持拖出隐藏延时；级联窗口直接拖出与文件夹拖动悬停已接入，但跨窗口手势和完整 OLE PIDL 虚拟 Shell 项接收仍待移植 |
| StartMenuDLL/MenuCommands.cpp | 完整上下文菜单、启动/管理员、打开位置、属性、删除、重命名、卸载、电源/系统命令 | 真实快捷方式固定/取消固定、启动、管理员、位置、属性、F2 重命名、Delete/回收站确认、常见电源命令、原生关机对话框、远程会话 Windows 安全入口、Win7 可配置主电源按钮与子菜单筛选；保留显式电源确认；原生 IContextMenu/2/3 系统扩展菜单从 GPUI 右键入口委托给 Shell（独立 STA、只使用自己的窗口）；新增显示器关闭、会话切换、无更新关机标志及权限恢复；右键同级创建文件夹/快捷方式与同名保护、用户名称及头像自定义点击命令已接入；仍需真实菜单操作、更新状态联动、混合关机及特殊命令验证。会话切换不写 HKLM UserSwitch，保留系统策略 |
| StartMenuDLL/MenuPaint.cpp, SkinManager.cpp | 样式、主题、字体、DPI、背景、皮肤配置、动画、声音及布局 | GPUI 无标题栏独立模糊窗口、可开关玻璃和透明度、工作区定位，支持用户皮肤 .skin/.skin7 数据资源、文本、变体作用域、布尔/单选组/数字/文本/颜色/自定义 PNG 和 BMP 图片选项、颜色、字体和边距；主菜单、搜索、跳转列表、级联子菜单的位图背景（24/32 位 DIB、PNG）、颜色遮罩、3/6 段缩放和缓存，以及菜单打开、子菜单、命令及拖放声音（系统别名或 WAV）已接入；源系统色/Immersive 调色板及回退链、DPI/触摸/搜索条件标志已接入（跨屏 DPI 变化重新解析）；重新打开菜单时刷新主题；根菜单和级联菜单的选中纯色及文字颜色、独立程序菜单皮肤、原生资源及已知文件夹图标、分区字体和边距、打开动画及子菜单滚动箭头已接入；图章/纹理/状态精灵尚未完整移植；实时主题变化、原生区域、完整 DPI 缩放/动画与精确尺寸仍待移植（开始按钮 hover 声音不做） |
| StartMenuDLL/Accessibility.cpp, TouchHelper.cpp | 键盘、屏幕阅读器、焦点、触摸与指针 | 搜索上下选择、Enter/Esc、菜单方向/Home/End、Shift+F10，GPUI 焦点、Button 无障碍角色及名称、自有窗口的菜单弹出事件通知（EnableAccessibility 可关闭事件）及触控设备扩大点击区域已接入；自有菜单与项目角色、展开/选中状态、触摸滚动期间防止悬停弹出已接入；完整屏幕阅读器交互、原生触摸惯性及反馈、真实桌面验证待完成 |
| StartMenu/StartMenu.cpp, StartMenuDLL/StartMenuDLL.cpp | 启动/退出/重启、单实例、外壳重启恢复、设置触发、开始入口及回退、热键、触发策略、多屏 | 继承可回退的独立钩子，增加各入口原生/替代配置、显式原生菜单回退和工作区几何；原项目 Win/Shift+Win 独立手势、左键/Shift+左键、中键、悬停与自定义命令模式已接入（默认只接管 Win 单键、开始按钮左键；不拦截其他组合键）；Both 旧式双菜单模式保留值并原生放行，源 CSMHotkey/WSMHotkey 编码、独立线程 RegisterHotKey、自定义热键设置与冲突失败放行已接入（默认未绑定，不注册 Win 组合键及保留系统键；原生菜单热键在松开修饰键后唤起）；完整桌面/生命周期验证待完成 |
| StartMenuDLL/StartButton.cpp | 原生开始按钮输入集成与自定义按钮 | 原生按钮左键通过低级鼠标钩子和只读 UI Automation 识别，新增多任务栏精确 StartButton 预取与中心点核验，存在不确定时保留系统原生行为；真实多屏、触控和其他快捷键回归待完成；外观替换、任务栏更改不做 |
| StartMenuHelper/StartMenuExt.cpp | 资源管理器 Pin to Start 菜单扩展、Shell Link 创建/删除 | 当前用户独立 Shell verb、CLI 路径固定；不改 Explorer 进程或 Arke 默认行为，视图中根据位置切换取消固定、完整 Shell PIDL 扩展仍待实现 |
| StartMenuHelper/ModernSettings*.cpp | 现代设置枚举、命令及 Shell 集成 | 读取 Windows 实际 XML、新旧 SettingIdentity 结构、MUI 资源、名称/关键词去重、按 host 选择系统激活途径；旧版系统程序路径限制，真实系统页面交互待验收 |
| StartMenuDLL/LogManager.cpp, Lib/Translations.cpp, ResourceHelper.cpp, LanguageSettingsHelper.cpp | 诊断、资源、翻译、多语言、帮助 | 可选诊断日志：沿用源类别遮罩和相对时间、记录菜单生命周期/目录计数/执行结果/索引结果，双文件限长，默认关闭，不记录用户查询和路径；自定义菜单标签的语言优先级与覆盖 INI 文件已接入；英文基础 UI 字典与可覆盖文字、RTL 基础行列方向及对应方向键已接入；其余日志分类、全语言覆盖及完整 RTL/资源/帮助待完成 |
| StartMenu/Legacy.cpp、安装/更新、兼容数据与策略 | 生命周期、兼容迁移、自启、卸载清理、升级及版本校验 | 当前用户自启注册/注销、CLI 启动配置、单实例消息窗口打开/切换/设置/重载/退出；每用户安装/升级时校验 SHA-256、保留上一版本 EXE、卸载时只清理自身注册和文件；CI 增加安装升级卸载冒烟测试；独立正式 Release 的 HTTPS 版本检查、下载自身版本、BCrypt SHA-256 检验、明确授权后通过安装器升级已接入；普通分支只生成 CI 工件，正式版本标签必须通过源码对照状态检查、编译、测试和安装冒烟才发布；其余兼容迁移待完成；老 OS 专属行为按 Windows 11 能力审核 |

完整源文件路径及 blob hash 保存在 reference/open-shell/source-files.tsv。
原始的 settings.json 保留其类型、组、默认值表达式和条件表达式；
其中 RADIO/IMAGE 等声明记录不全是独立选项，不能说已实现 369 个功能。

## 这次重写代码

`src/openshell/` 已进入库的正式编译目标：
- settings_text.rs：原配置语法（UTF-8/UTF-16LE、大小写、读取优先级、循环/深度限制、语言与条件、宏）。
- catalog.rs：实际源表中的 58 条标准命令、35 条 Win7 表记录、369 条设置表记录。
- custom_menu.rs：原始四份默认数据及三种样式的菜单转换、树构造、禁用项、列结构和搜索框去重。
- programs_tree.rs：原始 UTF-16LE FNV-1a、用户与公共目录合并、保留双源文件夹和新应用状态、排序和现代 Apps 入口。
- menu_history.rs：原始固定模式、固定目录选择、40 项 MRU、APP: 身份及删除/清空。
- 测试随模块编入 cargo test --lib，输入为原始默认配置及边界用例。

本轮替换旧 GPUI 实验 UI，接到上述真实菜单模型：
- commands.rs：原始 58 条命令的分派、系统命令与不支持项。
- runtime_settings.rs：源声明类型及默认值、配置覆盖、菜单配置和固定顺序。
- search_match.rs：Open-Shell 单词/词内匹配和核心测试。
- jump_port.rs：原始跳转列表分组、私有接口精确 IID 查询、公共 API 回退和实际 Shell 命令执行。
- navigation.rs：纵向环绕、列内首尾、横向导航。
- cascade.rs / ui/cascade.rs：子窗口级联定位、屏幕工作区限界、菜单组管理、真实文件夹异步加载、悬停、键盘与上下文；尚未完成实际桌面回归。
- new_programs.rs：源项目新安装时间窗口、系统安装宽限期、UserAssist 判断。
- modern_settings.rs / modern_port.rs：系统设置 XML、资源解析和实际系统页面激活。
- registry_policy.rs：只读组策略及默认值规则。
- catalog_watch.rs / lifecycle.rs：文件夹变化通知、登录自启、单实例命令和资源管理器固定集成。
- skin.rs / skin_port.rs：用户皮肤数据文件、颜色、字体、边距、变体、单选组和类型化选项；skin_bitmap.rs 解码与缩放位图、遮罩，主菜单及级联子窗口通过 GPUI 绘制。
- user_assist.rs：原始 UserAssist 记录解码、排序权重、异常记录测试；通过只读 Shell 适配读取。
- shell_port.rs：Shell 已知文件夹、应用目录、Shell Link、控制面板及公共跳转列表接口。
- ui.rs：独立 GPUI 开始菜单、实际菜单项、多栏/分层导航、右键及拖放、异步加载和查询取消。

这些是开发代码，不是验收结论。Windows 编译和完整桌面回归必须独立确认。
固定目录默认隔离到 RustStart 自己的配置存储，不修改已存在的 Open-Shell 目录；
实际 Shell link 创建已接入；支持源固定目录快捷方式显式复制到独立默认目录（不覆盖），自定义独立目录及变化监听；固定记录完整备份、嵌套文件夹导入和真实桌面仍待验收，XML 设置导入/导出已接入。原始默认固定行为并非“任选前 12 个应用”。

## 进入可发布状态的验收条件

1. 对照以上所有模块与原始设置清单，逐项记录代码入口、测试、系统限制、差异理由。
2. GPUI 真实开始菜单、应用目录/固定、搜索、跳转列表、子菜单、上下文、拖放、设置、皮肤、系统命令全部可用。
3. 在 Windows 11 实际桌面验证：仅开始入口被替换，所有任务栏行为及 Win+E、Win+Shift+S、Win+Tab、Win+X 等不受影响；退出后恢复原生。
4. 代码功能映射完成、Windows CI（包括实际 Shell 已知目录及隔离临时目录中的 Unicode .lnk 往返测试）全部通过后才发布供用户实机验收的版本。第 3 项由用户亲自验收；代码测试不是桌面验证，不得声称已验收。不可把旧预览重新包装为移植版。


## 本轮补全的辅助入口

- 设置页支持手动检查 RustStart 正式版本；启用源 Update 设置时也在启动后后台检查。
  排除预览版本和其他项目，更新页面必须属于本仓库；此前只打开发布页，现在新增明确用户点击后的校验安装（见下方最新进展）。

- `%LOCALAPPDATA%/RustStart/translations.ini` 支持源格式的语言区段（如 `[zh-CN]`、`[default]`、`[en-US]`），
  `translation-overrides.ini` 为同目录的平面覆盖文件。当前接入带 `$` 的自定义菜单标签，
  例如 `Menu.Programs=全部程序`；固定 GPUI 标签覆盖见下方最新进展。
- `packaging/install.ps1` 是构建产物的安装工具，应用运行时仍全为 Rust。
  不会自行下载，不会替换 Explorer、注册任务栏组件或清理用户配置。
  CI 在一次性 Windows runner 上验证首次安装、升级、卸载，生成待验收 artifact，
  不等同于正式 Release。

## 2026-12-21：源码行为补全

以下为新增的实际执行入口；CI 结果以各提交的 Actions 为准，不代表用户桌面已验收。

- menu_behavior.rs / trigger.rs：系统菜单延时、程序和分离项的百分比延时、助记键策略、安全的多显示器菜单几何、列布局、动画与提示超时模型。
- hooks.rs / ui/cascade.rs：独立 GPUI 窗口淡入/滑入、原生阴影选项、级联菜单位置、菜单滚动、避免触摸滚动误展开、菜单项无障碍语义；所有 HWND 修改仍限制在本进程窗口。
- ui.rs / shell_port.rs：文件夹单击打开、快捷方式真实目录、跳转列表访问键/箭头、末项选择、混合关机、待更新状态与 Windows 电源显示策略、右键菜单分组。
- platform.rs / ui/icons.rs：源项目图标缓存、延迟加载及预加载开关，资源编号图标（系统目录或指定绝对路径）、现代单色图标着色；保留彩色图标。
- skin.rs / skin_port.rs：独立程序菜单皮肤、各菜单区域的字体和边距、已有背景位图与遮罩；不打包原生 Windows 资源。
- update.rs / update_port.rs / packaging/install.ps1：只允许本仓库稳定版本及精确资源名；HTTPS 下载、SHA-256 双重校验、升级前旧版本保留、显式安装与成功清理。GitHub Release 发布必须使用对应 Cargo 版本的稳定 tag 并通过两个 CI job。
- translations.rs / ui_en.json：固定 GPUI 标签的 Ui.* 覆盖入口、内置部分英文标签，默认中文；已有 Menu.* 语言覆盖继续可用。

### 仍须补齐和核验的差异（不可用通过编译代替）

- GPUI 的 Windows 原生接收事件现只提供文件路径，仍需可兼容的 Shell IDList/PIDL 虚拟对象接收及跨级拖放悬停、精确排序和取消回归；不要为此改 Explorer 或系统任务栏。
- 原 SkinManager 中的选择态精灵、多层 pattern/emblem、Region、账户头像遮罩和相关效果未完全转成 GPUI 绘制；GDI FontSmoothing 与 GPUI 的字体栅格化不等价。
- TouchHelper 的完整原生手势状态、惯性边界反馈及无障碍树与导航行为和 RTL 镜像仍有差异，皮肤与所有固定提示文字的全部原语言资源未迁移。
- 已接入原 CheckForUpdates 的 WUA SystemInformation、系统更新通知 API 及注册表回退、Win10/11 更新协调器原始 IID/ABI 和关机标志；真实有待安装更新的 Windows 桌面仍须验证。源程序执行后单项快照 FadeOutItem 尚未移植。
- Windows 8/8.1 AeroGlass/Metro、旧原生开始屏幕级联及热角、原任务栏外观、原开始按钮皮肤、开始按钮右键替换均不执行。这是保留 Windows 11 原生任务栏及其他快捷键的范围边界。
- 当前安装器只在可识别的 per-user 安装中启用自动更新。便携版本用正式 Release 页面手动升级；若仓库不公开，需要可访问的发行下载通道，不能在客户端嵌入 GitHub 私有 token。

在上列核心差异完成或经明确范围确认前，不创建正式 tag/Release。CI 全绿只证明代码测试通过。

## GPUI 界面重构记录

- 恢复源码菜单的经典单列、经典双列、Win7 双列主菜单项目顺序和分栏。固定项纵向排列；搜索框、程序入口和关机按钮按原始菜单定义 放置；右键空白处保留设置、系统开始菜单和退出。
- 引入原版 Immersive/Immersive7 的源码皮肤描述和主菜单/子菜单背景资源，以及选择菜单样式的三张原始预览图。资源许可见 reference/open-shell/LICENSE。
- 设置页按 IDD_SETTINGS / IDD_STYLESETTINGS 的源布局组织：选择样式、基本/全部设置、搜索、多行选项卡、备份、确定、取消。保留现有配置、菜单编辑与迁移操作；未移植的 Windows 原生菜单 / 现代界面选项只读标记，不伪装成有效开关。
- 未宣称完成像素级或全部设置行为对等：其余内置皮肤、源皮肤图标框/箭头/分割选择等绘制资源、全部源控件和 Windows 桌面实际交互仍需移植或验收。任务栏与开始按钮外观仍保持原生。
