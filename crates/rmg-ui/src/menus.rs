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

/// The menus from `menus.tsv`, then rMagic's Help menu (`help.tsv`).
pub fn load() -> Vec<Menu> {
    let mut menus: Vec<Menu> = Vec::new();
    for line in include_str!("menus.tsv")
        .lines()
        .chain(include_str!("help.tsv").lines())
    {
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
/// (clamped) or at the end; other menus follow, in the order they were added, and Help
/// stays last.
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
    let at = all
        .iter()
        .position(|m| m.title == "Help")
        .unwrap_or(all.len());
    all.splice(at..at, added);
    all
}

/// The path of a menu option, as key bindings name it: "File > Open...".
pub fn path(title: &str, label: &str) -> String {
    format!("{title} > {label}")
}

/// The option at `path`: what a click on it does (a check button's new state is the
/// opposite of the one in `checks`).
pub fn find(
    menus: &[Menu],
    checks: &std::collections::HashMap<String, bool>,
    path: &str,
) -> Option<Pick> {
    let (title, label) = path.split_once(" > ")?;
    menus
        .iter()
        .filter(|m| m.title == title)
        .flat_map(|m| m.entries.iter())
        .find_map(|e| match e {
            Entry::Command {
                label: l,
                tcl,
                action,
            } if l == label => Some(if action.is_empty() {
                Pick::Tcl(tcl.clone())
            } else {
                Pick::Action(action.clone())
            }),
            Entry::Check { label: l, .. } if l == label => Some(Pick::Check(
                l.clone(),
                !checks.get(l).copied().unwrap_or(false),
            )),
            _ => None,
        })
}

/// Menu entries that are not available, with the reason shown as a tooltip (greyed out).
/// None now: every wrapper.tcl entry has its native action (the list stays for entries a
/// future Magic adds before rMagic supports them).
pub fn unavailable(_action: &str, _label: &str) -> Option<&'static str> {
    None
}

/// Splits " > " in the labels of rMagic's own entries (those with an action) into submenus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node<'a> {
    /// an entry, and the text shown for it (the last part of its label)
    Entry(&'a Entry, &'a str),
    /// a submenu: its title and what is in it
    Sub(&'a str, Vec<Node<'a>>),
}

/// The entries of a menu as a tree; entries of one submenu follow each other.
pub fn tree(entries: &[Entry]) -> Vec<Node<'_>> {
    let items: Vec<(&Entry, &str)> = entries
        .iter()
        .map(|e| match e {
            Entry::Command { label, .. } | Entry::Check { label, .. } => (e, label.as_str()),
            Entry::Separator => (e, ""),
        })
        .collect();
    group(&items)
}

fn group<'a>(items: &[(&'a Entry, &'a str)]) -> Vec<Node<'a>> {
    // a PDK's own label may contain " > "
    let split = |(e, l): (&'a Entry, &'a str)| match e {
        Entry::Command { action, .. } | Entry::Check { action, .. } if !action.is_empty() => {
            l.split_once(" > ")
        }
        _ => None,
    };
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&it) = items.get(i) {
        let Some((title, _)) = split(it) else {
            out.push(Node::Entry(it.0, it.1));
            i += 1;
            continue;
        };
        let sub: Vec<(&Entry, &str)> = items[i..]
            .iter()
            .map_while(|x| {
                split(*x)
                    .filter(|(t, _)| *t == title)
                    .map(|(_, l)| (x.0, l))
            })
            .collect();
        i += sub.len();
        out.push(Node::Sub(title, group(&sub)));
    }
    out
}

/// Draw the menu bar; `checks` holds the state of the check buttons (by label), `keys` the
/// keys shown beside the options (by [`path`]).
pub fn bar(
    ui: &mut egui::Ui,
    menus: &[Menu],
    checks: &mut std::collections::HashMap<String, bool>,
    keys: &std::collections::HashMap<String, String>,
) -> Option<Pick> {
    let mut pick = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for m in menus {
            ui.menu_button(m.title.as_str(), |ui| {
                items(ui, &m.title, &tree(&m.entries), checks, keys, &mut pick);
            });
        }
    });
    pick
}

/// The contents of one menu or submenu.
fn items(
    ui: &mut egui::Ui,
    title: &str,
    nodes: &[Node<'_>],
    checks: &mut std::collections::HashMap<String, bool>,
    keys: &std::collections::HashMap<String, String>,
    pick: &mut Option<Pick>,
) {
    for n in nodes {
        let (e, text) = match n {
            Node::Entry(e, text) => (*e, *text),
            Node::Sub(name, sub) => {
                ui.menu_button(*name, |ui| items(ui, title, sub, checks, keys, pick));
                continue;
            }
        };
        match e {
            Entry::Separator => {
                ui.separator();
            }
            Entry::Command { label, tcl, action } => {
                let why = unavailable(action, label);
                let mut b = egui::Button::new(text);
                if let Some(k) = keys.get(&path(title, label)) {
                    b = b.shortcut_text(k.as_str());
                }
                let r = ui.add_enabled(why.is_none(), b);
                let r = match why {
                    Some(w) => r.on_disabled_hover_text(w),
                    None => r,
                };
                if r.clicked() {
                    *pick = Some(if action.is_empty() {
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
                let k = keys.get(&path(title, label));
                let text = (
                    text,
                    egui::Atom::grow(),
                    egui::RichText::new(k.map_or("", String::as_str)).weak(),
                );
                let r = ui.add_enabled(why.is_none(), egui::Checkbox::new(&mut on, text));
                let r = match why {
                    Some(w) => r.on_disabled_hover_text(w),
                    None => r,
                };
                if r.changed() {
                    checks.insert(label.clone(), on);
                    *pick = Some(Pick::Check(label.clone(), on));
                    ui.close();
                }
            }
        }
    }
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
        ("Auto DRC", true) => "drc on".into(),
        ("Auto DRC", false) => "drc off".into(),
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
        let last: Vec<&str> = m.iter().rev().take(2).map(|m| m.title.as_str()).collect();
        assert_eq!(last, ["Help", "Devices"], "Help stays at the right end");
    }

    #[test]
    fn help_has_submenus() {
        let m = load();
        let help = m.last().expect("Help");
        assert_eq!(help.title, "Help");
        let t = tree(&help.entries);
        let subs: Vec<(&str, usize)> = t
            .iter()
            .filter_map(|n| match n {
                Node::Sub(s, l) => Some((*s, l.len())),
                Node::Entry(..) => None,
            })
            .collect();
        assert_eq!(
            subs,
            [
                ("Tutorials", 11),
                ("Tcl Tutorials", 2),
                ("Scheme Tutorials (old)", 3),
                ("Open Practice Cell", 10)
            ]
        );
        // an option in a submenu is found by its whole path (key bindings, ::rmg::menu)
        assert_eq!(
            find(
                &m,
                &Default::default(),
                "Help > Tutorials > 1 Getting Started"
            ),
            Some(Pick::Action("doc:tutorials/tut1.pdf".into()))
        );
        // a PDK's label is left alone
        let e = [Entry::Command {
            label: "a > b".into(),
            tcl: "x".into(),
            action: String::new(),
        }];
        assert!(matches!(tree(&e)[..], [Node::Entry(_, "a > b")]));
    }

    #[test]
    fn menus_match_wrapper_tcl() {
        let m = load();
        let titles: Vec<&str> = m.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(
            titles,
            ["File", "Edit", "Cell", "Window", "Layers", "Drc", "Options", "Help"]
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
            // File: wrapper.tcl's 7 + Console, Export Window, MCP Server;
            // Edit: wrapper.tcl's 17 + Select Layer; Window: wrapper.tcl's 25, its 6 grid sizes as one;
            // Drc: wrapper.tcl's 5 + Error List, Auto DRC; Options: wrapper.tcl's 11 + Theme (3), Box Style,
            // Key Bindings
            [10, 18, 13, 20, 4, 7, 16]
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
