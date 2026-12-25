// SPDX-License-Identifier: MIT
//! Magic's layout-window menus (docs/spec/06-front-end.md, P5-3).
//!
//! The entries come from `menus.tsv`, extracted from Magic's `tcltk/wrapper.tcl` by
//! `docs/plan/P5-frontend/scripts/extract_menus.py`: same menus, entries and order. An entry
//! without an `action` sends its Tcl command to Magic unchanged; the others are native
//! replacements for Tk-only commands (file dialogs, prompts, quit, manager windows).

use eframe::egui;

/// One menu entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A command: label, Tcl script (sent to Magic) and native action (may be empty).
    Command {
        label: String,
        tcl: String,
        action: String,
    },
    /// A check button: label, the wrapper's Tcl variable, native action (may be empty).
    Check {
        label: String,
        var: String,
        action: String,
    },
    /// A separator line.
    Separator,
}

/// A menu (title and entries).
#[derive(Clone, Debug)]
pub struct Menu {
    /// menu title (File, Edit, ...)
    pub title: String,
    /// entries in wrapper.tcl's order
    pub entries: Vec<Entry>,
}

/// What the user picked in the menu bar this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Send this Tcl script to Magic.
    Tcl(String),
    /// Run a native action (e.g. `open:mag`, `quit`).
    Action(String),
    /// A check button changed: label and new state.
    Check(String, bool),
}

/// The menus from `menus.tsv`.
pub fn load() -> Vec<Menu> {
    let mut menus: Vec<Menu> = Vec::new();
    for line in include_str!("menus.tsv").lines() {
        if line.starts_with('#') || line.starts_with("menu\t") || line.trim().is_empty() {
            continue;
        }
        let c: Vec<&str> = line.split('\t').collect();
        let get = |i: usize| c.get(i).copied().unwrap_or("").to_string();
        let title = get(0);
        let entry = match c.get(1).copied().unwrap_or("") {
            "separator" => Entry::Separator,
            "check" => Entry::Check {
                label: get(2),
                var: get(3),
                action: get(4),
            },
            _ => Entry::Command {
                label: get(2),
                tcl: get(3),
                action: get(4),
            },
        };
        match menus.last_mut() {
            Some(m) if m.title == title => m.entries.push(entry),
            _ => menus.push(Menu {
                title,
                entries: vec![entry],
            }),
        }
    }
    menus
}

/// The menus scripts and PDKs added (`::rmg::um_state`, from bsitools.tcl / toolkit.tcl's
/// `add_menu*` / `add_toolkit_*`, and Tk menu additions such as a PDK's
/// `.titlebar.mbuttons.file.toolmenu insert 4 command ...`): one line per item,
/// tab-separated (title, kind, label, command). The kind is `command` or `separator`,
/// with `@index` for an item inserted at a Tk menu index.
///
/// Items for a menu that is already in `base` (File, Drc, ...) go into it, at their index
/// (clamped) or at the end; other menus follow, in the order they were added.
pub fn merge_user_menus(base: &[Menu], s: &str) -> Vec<Menu> {
    let mut all = base.to_vec();
    let mut added: Vec<Menu> = Vec::new();
    for line in s.lines().filter(|l| !l.trim().is_empty()) {
        let c: Vec<&str> = line.splitn(4, '\t').collect();
        let (title, kind) = (
            c.first().copied().unwrap_or(""),
            c.get(1).copied().unwrap_or(""),
        );
        let (kind, at) = match kind.split_once('@') {
            Some((k, i)) => (k, i.parse::<usize>().ok()),
            None => (kind, None),
        };
        let entry = if kind == "separator" {
            Entry::Separator
        } else {
            Entry::Command {
                label: c.get(2).copied().unwrap_or("").to_string(),
                tcl: c.get(3).copied().unwrap_or("").to_string(),
                action: String::new(),
            }
        };
        let menu = match all.iter_mut().find(|m| m.title == title) {
            Some(m) => m,
            None => match added.iter().position(|m| m.title == title) {
                Some(i) => &mut added[i],
                None => {
                    added.push(Menu {
                        title: title.to_string(),
                        entries: Vec::new(),
                    });
                    let last = added.len() - 1;
                    &mut added[last]
                }
            },
        };
        match at {
            Some(i) => {
                let i = i.min(menu.entries.len());
                menu.entries.insert(i, entry);
            }
            None => menu.entries.push(entry),
        }
    }
    all.extend(added);
    all
}

/// Menu entries that are not available, with the reason shown as a tooltip (greyed out).
/// None now: every wrapper.tcl entry has its native action (the list stays for entries a
/// future Magic adds before rMagic supports them).
pub fn unavailable(_action: &str, _label: &str) -> Option<&'static str> {
    None
}

/// Draw the menu bar; `checks` holds the state of the check buttons (by label).
pub fn bar(
    ui: &mut egui::Ui,
    menus: &[Menu],
    checks: &mut std::collections::HashMap<String, bool>,
) -> Option<Pick> {
    let mut pick = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for m in menus {
            ui.menu_button(m.title.as_str(), |ui| {
                for e in &m.entries {
                    match e {
                        Entry::Separator => {
                            ui.separator();
                        }
                        Entry::Command { label, tcl, action } => {
                            let why = unavailable(action, label);
                            let r =
                                ui.add_enabled(why.is_none(), egui::Button::new(label.as_str()));
                            let r = match why {
                                Some(w) => r.on_disabled_hover_text(w),
                                None => r,
                            };
                            if r.clicked() {
                                pick = Some(if action.is_empty() {
                                    Pick::Tcl(tcl.clone())
                                } else {
                                    Pick::Action(action.clone())
                                });
                                ui.close();
                            }
                        }
                        Entry::Check { label, action, .. } => {
                            let why = unavailable(action, label);
                            let mut on = checks.get(label).copied().unwrap_or(false);
                            let r = ui.add_enabled(
                                why.is_none(),
                                egui::Checkbox::new(&mut on, label.as_str()),
                            );
                            let r = match why {
                                Some(w) => r.on_disabled_hover_text(w),
                                None => r,
                            };
                            if r.changed() {
                                checks.insert(label.clone(), on);
                                pick = Some(Pick::Check(label.clone(), on));
                                ui.close();
                            }
                        }
                    }
                }
            });
        }
    });
    pick
}

/// The Tcl script for a check button change (as wrapper.tcl's -command for that check).
pub fn check_tcl(label: &str, on: bool) -> Option<String> {
    Some(match (label, on) {
        ("Display units", true) => "magic::units print".into(),
        ("Display units", false) => "magic::units noprint".into(),
        ("Netlist Window", _) => {
            "if {[windownames netlist] != {}} {closewindow [windownames netlist]} else {specialopen netlist}".into()
        }
        ("Colormap Window", _) => {
            "if {[windownames color] != {}} {closewindow [windownames color]} else {specialopen color}".into()
        }
        ("Crosshair", false) => "crosshair off".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_menus_parse() {
        let m = merge_user_menus(&[], "Devices 1\tcommand\tnfet\tmagic::gencell sky130::nfet {}\nDevices 1\tseparator\t\t\nTools\tcommand\tHello\tputs hi");
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].title, "Devices 1");
        assert_eq!(m[0].entries.len(), 2);
        assert!(
            matches!(&m[0].entries[0], Entry::Command { tcl, .. } if tcl == "magic::gencell sky130::nfet {}")
        );
        assert_eq!(m[0].entries[1], Entry::Separator);
    }

    #[test]
    fn user_items_go_into_magics_menus() {
        // IHP's callback: Drc gets an item at the end; File gets "Import SPICE" and then a
        // separator, both inserted at index 4 (so the separator comes first)
        let base = load();
        let n_file = base
            .iter()
            .find(|m| m.title == "File")
            .map_or(0, |m| m.entries.len());
        let n_drc = base
            .iter()
            .find(|m| m.title == "Drc")
            .map_or(0, |m| m.entries.len());
        let m = merge_user_menus(
            &base,
            "Drc\tcommand\tDRC Routing\tdrc style drc(routing)\n\
             File\tcommand@4\tImport SPICE\tsg13g2::importspice\n\
             File\tseparator@4\t\t\n\
             Devices\tcommand\tnmos (MOSFET)\tmagic::gencell sg13g2::sg13_lv_nmos",
        );
        assert_eq!(m.len(), base.len() + 1, "only Devices is a new menu");
        let file = m.iter().find(|m| m.title == "File").expect("File");
        assert_eq!(file.entries.len(), n_file + 2);
        assert_eq!(file.entries[4], Entry::Separator);
        assert!(
            matches!(&file.entries[5], Entry::Command { label, .. } if label == "Import SPICE")
        );
        let drc = m.iter().find(|m| m.title == "Drc").expect("Drc");
        assert_eq!(drc.entries.len(), n_drc + 1);
        assert!(
            matches!(drc.entries.last(), Some(Entry::Command { tcl, .. }) if tcl == "drc style drc(routing)")
        );
        assert_eq!(m.last().map(|m| m.title.as_str()), Some("Devices"));
    }

    #[test]
    fn menus_match_wrapper_tcl() {
        let m = load();
        let titles: Vec<&str> = m.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(
            titles,
            ["File", "Edit", "Cell", "Window", "Layers", "Drc", "Options"]
        );
        let count = |t: &str| {
            m.iter()
                .find(|m| m.title == t)
                .map(|m| m.entries.iter().filter(|e| **e != Entry::Separator).count())
                .unwrap_or(0)
        };
        assert_eq!(
            [
                count("File"),
                count("Edit"),
                count("Cell"),
                count("Window"),
                count("Layers"),
                count("Drc"),
                count("Options")
            ],
            // File: wrapper.tcl's 7 + Console, Export Window, MCP Server, About;
            // Options: wrapper.tcl's 11 + Key Bindings
            [11, 17, 13, 25, 4, 5, 12]
        );
        // first and last entries of the Edit menu, as in wrapper.tcl
        let edit = &m[1].entries;
        assert!(
            matches!(&edit[0], Entry::Command { label, tcl, .. } if label == "Delete" && tcl == "delete")
        );
        assert!(
            matches!(edit.last(), Some(Entry::Command { action, .. }) if action == "window:texthelper")
        );
    }
}
