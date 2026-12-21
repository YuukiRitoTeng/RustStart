//! Source-guided Rust port of Open-Shell's Start Menu, not a new launcher.
//! Reference inputs and MIT notice: reference/open-shell/.
pub mod settings_text;
pub mod custom_menu;
pub mod menu_editor;
pub mod catalog;
pub mod programs_tree;
pub mod menu_history;
pub mod commands;
pub mod runtime_settings;
pub mod search_match;

pub mod user_assist;
pub mod settings_backup;

pub mod navigation;
pub mod new_programs;
pub mod modern_settings;

#[cfg(windows)]
pub mod registry_policy;
pub mod skin;
pub mod cascade;
pub mod search_groups;
pub mod skin_bitmap;
pub mod diagnostics;
pub mod translations;
pub mod update;
pub mod menu_behavior;
