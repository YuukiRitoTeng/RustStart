# Open-Shell reference inputs

Open-Shell v4.4.198, commit b2070640ffbe047791de25f83063fb62bbc7d22f.
Source: https://github.com/Open-Shell/Open-Shell-Menu/tree/b2070640ffbe047791de25f83063fb62bbc7d22f

Classic Shell © 2009–2017 Ivo Beltchev; Open-Shell © 2017–2018 The Open-Shell Team. MIT license (LICENSE).

- classic1/2, win7/81: extracted original g_DefaultStartMenu1/2/7/781 text in Src/StartMenu/StartMenuDLL/SettingsUI.cpp.
- win7_suffix: g_StartMenuItems7b from CustomMenu.cpp.
- commands.json and command7.json: original standard command tables g_StdMenu and g_StdCommands7, with C++ symbolic IDs retained.
- settings.json: declarations in g_Settings (including group/radio options, hidden, legacy, taskbar and button options). Original initializer expressions are preserved for future typed port. It is an inventory, NOT evidence that all settings have been implemented.
- source-files.tsv: pinned source file manifest for StartMenu executable, DLL, and helper; no executable C++ code is linked.

The user's explicit scope excludes taskbar replacement, painting, styling and custom Start button visuals; preserve their definitions for audit, not execution. The menus may open the Windows taskbar settings page at user request. Other original functionality is tracked until implemented.
