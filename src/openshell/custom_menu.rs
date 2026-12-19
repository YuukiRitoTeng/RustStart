//! Rust data model and parser for CustomMenu.cpp. No UI, command execution or
//! Explorer mutation here. The original menu text is a bundled MIT reference.
use super::{catalog::{self, StandardCommand}, settings_text::{SettingsText, TreeNode, eq_key, tokens}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuStyle { Classic1, Classic2, #[default] Win7 }

#[derive(Clone, Copy, Debug)]
pub struct MenuOptions {
    pub modern_os: bool,
    pub programs_inline: bool,
    pub include_modern_apps: bool,
    pub control_panel_categories: bool,
}
impl Default for MenuOptions {
    fn default() -> Self {
        Self { modern_os: true, programs_inline: true, include_modern_apps: true, control_panel_categories: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind { Command, Separator, ColumnPadding, ColumnBreak, Ignore }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub name: String,
    pub kind: ItemKind,
    pub command: Option<String>,
    pub standard: Option<&'static StandardCommand>,
    pub link: Option<String>,
    pub label: Option<String>,
    pub tip: Option<String>,
    pub icon: Option<String>,
    /// All flags, including unknown flags, kept for lossless future migration.
    pub flags: Vec<String>,
    pub children: Vec<MenuItem>,
}
impl MenuItem {
    pub fn has_flag(&self, flag: &str) -> bool { self.flags.iter().any(|f| eq_key(f, flag)) }
    fn add_flag(&mut self, flag: &str) {
        if !self.has_flag(flag) { self.flags.push(flag.to_owned()); }
    }
    pub fn is_command(&self, name: &str) -> bool {
        self.kind == ItemKind::Command && self.command.as_deref().is_some_and(|c| eq_key(c, name))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuLayout {
    pub style: MenuStyle,
    pub items: Vec<MenuItem>,
    pub no_implicit_recent: bool,
}

pub fn default_menu(style: MenuStyle, modern_os: bool) -> &'static str {
    match style {
        MenuStyle::Classic1 => include_str!("../../reference/open-shell/classic1.txt"),
        MenuStyle::Classic2 => include_str!("../../reference/open-shell/classic2.txt"),
        MenuStyle::Win7 if modern_os => include_str!("../../reference/open-shell/win81.txt"),
        MenuStyle::Win7 => include_str!("../../reference/open-shell/win7.txt"),
    }
}

fn expand_win7(original: &str, options: MenuOptions) -> SettingsText {
    let doc = SettingsText::parse(original);
    let mut root = vec!["COLUMN_PADDING".to_owned(),"ProgramsMenu".into(),"SearchBoxItem".into(),"COLUMN_BREAK".into()];
    let mut standard_fields = Vec::new();
    // Original sequential ItemN contract: first missing command and link ends
    // the list; disabled items remain in configuration but not the menu.
    for i in 1..=doc.tree("Items").len().max(original.lines().count()) + 1 {
        let name = format!("Item{i}");
        let flags = doc.find(&format!("{name}.Settings")).unwrap_or("");
        if flags.contains("ITEM_DISABLED") { continue; }
        let command = doc.find(&format!("{name}.Command"));
        let link = doc.find(&format!("{name}.Link"));
        if command.is_none() && link.is_none() { break; }
        if command.is_some_and(|c| ["shutdown_box","recent_programs","search_box","programs"].iter().any(|s| eq_key(c,s))) {
            continue;
        }
        if command.is_some_and(|c| eq_key(c,"separator")) {
            root.push("SEPARATOR".into());
        } else {
            root.push(name.clone());
        }
        if let Some(standard) = command.and_then(catalog::standard7) {
            for (key, value) in [("Link",standard.link.as_deref()),("Label",standard.label.as_deref()),("Icon",standard.icon.as_deref()),("Tip",standard.tip.as_deref())] {
                let key = format!("{name}.{key}");
                if doc.find(&key).is_none() {
                    if let Some(value) = value { standard_fields.push((key,value.to_owned())); }
                }
            }
        }
    }
    root.extend(["COLUMN_PADDING".to_owned(),"ShutdownBoxItem".into()]);
    let mut expanded = SettingsText::parse(&format!("Items={}\n",root.join(", ")));
    // The leading space/comma in upstream suffix completes the Items row;
    // ours already assembled that row, so take the rest of the same resource.
    let suffix = include_str!("../../reference/open-shell/win7_suffix.txt");
    expanded.append(suffix.split_once('\n').map(|(_,rest)| rest).unwrap_or(""));
    expanded.append(original);
    for (key,value) in standard_fields { expanded.set(&key,&value); }
    if !options.modern_os || options.programs_inline || !options.include_modern_apps {
        expanded.set("ProgramsMenu.Items", "");
    }
    expanded
}

fn make_item(doc: &SettingsText, node: TreeNode, options: MenuOptions) -> MenuItem {
    let field = |field: &str| doc.find(&format!("{}.{field}",node.name)).map(str::to_owned);
    let mut kind = ItemKind::Command;
    for (name, value) in [("SEPARATOR",ItemKind::Separator),("COLUMN_PADDING",ItemKind::ColumnPadding),("COLUMN_BREAK",ItemKind::ColumnBreak)] {
        if eq_key(&node.name,name) { kind = value; break; }
    }
    let command = field("Command");
    let standard = command.as_deref().and_then(catalog::standard);
    let mut link = field("Link").map(|link| {
        link.split_once('|').map(|(_,rest)| rest.trim_start_matches(' ').to_owned()).unwrap_or(link)
    });
    if options.control_panel_categories && command.as_deref().is_some_and(|c| eq_key(c,"control_panel")) && link.is_none() {
        link = Some("::{26EE0668-A00A-44D7-9371-BEB064C98683}".into());
    }
    let mut item = MenuItem {
        name: node.name.clone(), kind, standard, command, link,
        label: field("Label"), tip: field("Tip"), icon: field("Icon"),
        flags: field("Settings").map(|value| tokens(&value,", \t|;")).unwrap_or_default(),
        children: node.children.into_iter().map(|n| make_item(doc,n,options)).collect(),
    };
    if let Some(standard7) = item.command.as_deref().and_then(catalog::standard7) {
        if standard7.flags.as_deref() == Some("CStdCommand7::ITEM_SINGLE") { item.add_flag("NOEXPAND"); }
        if standard7.flags.as_deref() == Some("CStdCommand7::ITEM_FOLDER") { item.flags.retain(|f| !eq_key(f,"NOEXPAND")); }
    }
    item
}

/// Build the original hierarchical menu model. The GPUI renderer and command
/// dispatcher consume this model in later migration work.
pub fn parse_menu(style: MenuStyle, text: &str, options: MenuOptions) -> MenuLayout {
    let doc = if style == MenuStyle::Win7 { expand_win7(text,options) } else { SettingsText::parse(text) };
    let mut items: Vec<_> = doc.tree("Items").into_iter().map(|n| make_item(&doc,n,options)).collect();
    fn recent(items: &[MenuItem]) -> bool {
        items.iter().any(|i| i.is_command("recent_programs") || recent(&i.children))
    }
    let no_implicit_recent = recent(&items);
    if !items.iter().any(|i| i.kind == ItemKind::ColumnBreak) {
        if let Some(index) = items.iter().rposition(|i| i.is_command("programs")) {
            items.insert(index + 1, make_item(&doc, TreeNode { name:"COLUMN_BREAK".into(),children:Vec::new() },options));
        }
    }
    // Upstream flattened tree stores siblings before their descendant groups.
    fn dedup_search(items: &mut [MenuItem], first: &mut bool) {
        for item in items.iter_mut() {
            if item.is_command("search_box") {
                if *first { item.kind = ItemKind::Ignore; } else { *first = true; }
            }
        }
        for item in items.iter_mut() { dedup_search(&mut item.children,first); }
    }
    dedup_search(&mut items,&mut false);
    MenuLayout { style,items,no_implicit_recent }
}

pub fn default_layout(style: MenuStyle, options: MenuOptions) -> MenuLayout {
    parse_menu(style,default_menu(style,options.modern_os),options)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn flatten<'a>(items: &'a [MenuItem], out: &mut Vec<&'a MenuItem>) {
        for item in items { out.push(item); flatten(&item.children,out); }
    }
    #[test]
    fn all_original_defaults_parse() {
        for (style,modern) in [(MenuStyle::Classic1,true),(MenuStyle::Classic2,true),(MenuStyle::Win7,true),(MenuStyle::Win7,false)] {
            let layout = default_layout(style,MenuOptions { modern_os: modern, ..Default::default() });
            let mut all = Vec::new(); flatten(&layout.items,&mut all);
            assert!(all.iter().any(|i| i.is_command("programs")));
            assert!(all.iter().any(|i| i.is_command("shutdown_box")));
            assert_eq!(all.iter().filter(|i| i.is_command("search_box")).count(),1);
            assert!(all.iter().filter(|i| i.kind == ItemKind::Command && i.command.is_some()).all(|i| i.standard.is_some()), "{style:?}");
        }
    }
    #[test]
    fn win7_items_and_defaults() {
        let text = "Item1.Command=downloads\nItem1.Settings=ITEM_DISABLED\nItem2.Command=pc_settings\nItem3.Command=separator\nItem4.Command=search_box\nItem5.Link=Example | C:\\Example\n";
        let layout = parse_menu(MenuStyle::Win7,text,MenuOptions::default());
        let mut all=Vec::new(); flatten(&layout.items,&mut all);
        assert!(!all.iter().any(|i| i.is_command("downloads")));
        assert_eq!(all.iter().filter(|i| i.is_command("search_box")).count(),1);
        let settings=all.iter().find(|i| i.is_command("pc_settings")).unwrap();
        assert!(settings.has_flag("NOEXPAND"));
        assert!(settings.link.as_deref().unwrap().starts_with("shell:appsfolder"));
        assert_eq!(all.iter().find(|i| i.name=="Item5").unwrap().link.as_deref(),Some("C:\\Example"));
    }
    #[test]
    fn custom_tree_flags_and_search() {
        let text="Items=P,A,B,R\nP.Command=programs\nP.Items=C\nC.Command=apps\nC.Settings=NOEXPAND, TRACK_RECENT\nA.Command=search_box\nB.Command=search_box\nR.Command=recent_programs\n";
        let layout=parse_menu(MenuStyle::Classic2,text,MenuOptions::default());
        assert!(layout.no_implicit_recent);
        assert_eq!(layout.items[1].kind,ItemKind::ColumnBreak);
        assert!(!layout.items[0].children[0].has_flag("NOEXPAND"));
        assert!(layout.items[0].children[0].has_flag("TRACK_RECENT"));
        assert_eq!(layout.items[3].kind,ItemKind::Ignore);
    }
}
