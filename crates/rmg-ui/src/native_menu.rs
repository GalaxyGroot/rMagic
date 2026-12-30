// SPDX-License-Identifier: MIT
//! The macOS menu bar: the same menus as the in-window egui menu bar ([`crate::menus`],
//! from Magic's wrapper.tcl), shown at the top of the screen as native applications do
//! (the design of Rxcircuit's `native_menu.rs`). Windows and Linux keep the in-window bar.
//!
//! The plan (which items, enabled or not, check items) is pure and built on every
//! platform, so it is tested without `NSApplication`; only [`macos`] calls `muda`. A native
//! item gives the same [`Pick`] as a click on the egui entry, so it runs exactly the same
//! code (in the window used last, as Tk's wrapper menus act on their own window).
//!
//! Shortcuts: Magic's keys are plain keys typed in the layout window (its macros), so they
//! stay with the window: as native accelerators they would also be taken while typing in
//! the console. They are only shown, grey and lined up on the right as in the in-window
//! menus ([`macos::title`]). Native accelerators are only Cmd+K (File ▸ Console) and the
//! application menu's Cmd+Q (Quit, with the unsaved-cells check) and Cmd+H.

use crate::menus::{tree, unavailable, Entry, Menu, Node, Pick};

/// One item of the native menu plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanItem {
    /// A command: label, enabled, what it does.
    Command {
        /// label
        label: String,
        /// the option's keys in the layout window, shown on the right (may be empty)
        keys: String,
        /// enabled (false: not available, as greyed out in the egui menu)
        enabled: bool,
        /// what a click does
        pick: Pick,
        /// Cmd+<key> accelerator, if any (lower-case letter)
        cmd_key: Option<char>,
    },
    /// A check item: label, enabled.
    Check {
        /// label
        label: String,
        /// the text shown: the last part of the label in a submenu
        shown: String,
        /// the option's keys in the layout window, shown on the right (may be empty)
        keys: String,
        /// enabled
        enabled: bool,
    },
    /// A separator.
    Separator,
    /// A submenu: title and items.
    Sub(String, Vec<PlanItem>),
}

/// Space between the longest label of a menu and its longest keys, in points.
const GAP: f64 = 24.0;

/// Where the keys of a menu end, from the `(label, keys)` widths of its items: all keys
/// line up there on the right, clear of every label.
pub fn keys_end(widths: &[(f64, f64)]) -> f64 {
    let most = |f: fn(&(f64, f64)) -> f64| widths.iter().map(f).fold(0.0, f64::max);
    (most(|w| w.0) + GAP + most(|w| w.1)).ceil()
}

/// The native plan of the menus: (title, items) per menu, in order; `keys` by option path.
pub fn plan(
    menus: &[Menu],
    keys: &std::collections::HashMap<String, String>,
) -> Vec<(String, Vec<PlanItem>)> {
    menus
        .iter()
        .map(|m| (m.title.clone(), nodes(&m.title, &tree(&m.entries), keys)))
        .collect()
}

fn nodes(
    title: &str,
    tree: &[Node<'_>],
    keys: &std::collections::HashMap<String, String>,
) -> Vec<PlanItem> {
    let key = |label: &str| {
        keys.get(&crate::menus::path(title, label))
            .cloned()
            .unwrap_or_default()
    };
    tree.iter()
        .map(|n| match n {
            Node::Sub(name, sub) => PlanItem::Sub(name.to_string(), nodes(title, sub, keys)),
            Node::Entry(Entry::Separator, _) => PlanItem::Separator,
            Node::Entry(Entry::Command { label, tcl, action }, text) => PlanItem::Command {
                label: text.to_string(),
                keys: key(label),
                enabled: unavailable(action, label).is_none(),
                pick: if action.is_empty() {
                    Pick::Tcl(tcl.clone())
                } else {
                    Pick::Action(action.clone())
                },
                cmd_key: (action == "window:console").then_some('k'),
            },
            Node::Entry(Entry::Check { label, action, .. }, text) => PlanItem::Check {
                label: label.clone(),
                shown: text.to_string(),
                keys: key(label),
                enabled: unavailable(action, label).is_none(),
            },
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub mod macos {
    //! The native menu bar itself (main thread only).
    use super::{keys_end, plan, PlanItem};
    use crate::menus::{Menu, Pick};
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{
        CheckMenuItem, Menu as MudaMenu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
    };
    use objc2::rc::Retained;
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSAttributedStringNSStringDrawing, NSColor, NSFont, NSFontAttributeName,
        NSForegroundColorAttributeName, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
        NSTextAlignment, NSTextTab,
    };
    use objc2_foundation::{
        NSArray, NSAttributedString, NSDictionary, NSMutableAttributedString, NSRange, NSString,
    };
    use std::collections::HashMap;
    use std::sync::mpsc;

    /// What a native item does.
    enum Act {
        Pick(Pick),
        /// a check item: its label (the new state is read from the item)
        Check(String),
    }

    /// The installed menu bar (kept alive by the app).
    pub struct NativeMenu {
        _menu: MudaMenu,
        acts: HashMap<MenuId, Act>,
        checks: Vec<(String, CheckMenuItem)>,
        events: mpsc::Receiver<MenuEvent>,
        /// leaf items created
        pub count: usize,
    }

    fn code(c: char) -> Option<Code> {
        Some(match c {
            'k' => Code::KeyK,
            'q' => Code::KeyQ,
            _ => return None,
        })
    }

    /// An item's text: its label, then its keys in grey, ending `end` points from the left.
    #[allow(unsafe_code)]
    pub fn title(label: &str, keys: &str, end: f64) -> Retained<NSAttributedString> {
        let name = NSString::from_str(label);
        let all = NSString::from_str(&format!("{label}\t{keys}"));
        let out = NSMutableAttributedString::from_nsstring(&all);
        // SAFETY: the options dictionary is empty, so it has no value of a wrong type.
        let tab = unsafe {
            NSTextTab::initWithTextAlignment_location_options(
                NSTextTab::alloc(),
                NSTextAlignment::Right,
                end,
                &NSDictionary::new(),
            )
        };
        let style = NSMutableParagraphStyle::new();
        style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));
        let whole = NSRange::new(0, all.length());
        let grey = NSRange::new(name.length(), all.length() - name.length());
        // SAFETY: each attribute gets the class AppKit defines for it (NSFont,
        // NSParagraphStyle, NSColor), and both ranges are inside the text: `name` is its
        // start, and lengths are in UTF-16 units as AppKit counts them. The names are
        // constants of AppKit.
        unsafe {
            let font = NSFont::menuFontOfSize(0.0);
            out.addAttribute_value_range(NSFontAttributeName, &font, whole);
            out.addAttribute_value_range(NSParagraphStyleAttributeName, &style, whole);
            // (the label has no colour, so AppKit picks it: dark mode, highlighted, ...)
            let colour = NSColor::secondaryLabelColor();
            out.addAttribute_value_range(NSForegroundColorAttributeName, &colour, grey);
        }
        Retained::into_super(out)
    }

    /// The width of `text` in the menu font.
    #[allow(unsafe_code)]
    fn width(text: &str) -> f64 {
        let s = NSMutableAttributedString::from_nsstring(&NSString::from_str(text));
        let whole = NSRange::new(0, s.length());
        // SAFETY: the font attribute takes an NSFont; the range is the whole text.
        unsafe {
            s.addAttribute_value_range(NSFontAttributeName, &NSFont::menuFontOfSize(0.0), whole);
        }
        s.size().width
    }

    /// Fills submenus, collecting what their items do.
    struct Build<'a> {
        acts: &'a mut HashMap<MenuId, Act>,
        checks: &'a mut Vec<(String, CheckMenuItem)>,
        count: &'a mut usize,
        checked: &'a dyn Fn(&str) -> bool,
    }

    impl Build<'_> {
        fn fill(&mut self, sub: &Submenu, items: Vec<PlanItem>) -> Result<(), muda::Error> {
            let widths: Vec<(f64, f64)> = items
                .iter()
                .filter_map(|i| match i {
                    PlanItem::Command { label, keys, .. } => Some((width(label), width(keys))),
                    PlanItem::Check { shown, keys, .. } => Some((width(shown), width(keys))),
                    PlanItem::Sub(title, _) => Some((width(title), 0.0)),
                    PlanItem::Separator => None,
                })
                .collect();
            let end = keys_end(&widths);
            for it in items {
                match it {
                    PlanItem::Separator => sub.append(&PredefinedMenuItem::separator())?,
                    PlanItem::Sub(name, items) => {
                        let inner = Submenu::new(&name, true);
                        self.fill(&inner, items)?;
                        sub.append(&inner)?;
                    }
                    PlanItem::Command {
                        label,
                        keys,
                        enabled,
                        pick,
                        cmd_key,
                    } => {
                        let acc = cmd_key
                            .and_then(code)
                            .map(|c| Accelerator::new(Modifiers::META, c));
                        let item = MenuItem::new(&label, enabled, acc);
                        if !keys.is_empty() {
                            item.set_attributed_title(Some(&title(&label, &keys, end)));
                        }
                        sub.append(&item)?;
                        self.acts.insert(item.id().clone(), Act::Pick(pick));
                        *self.count += 1;
                    }
                    PlanItem::Check {
                        label,
                        shown,
                        keys,
                        enabled,
                    } => {
                        let item =
                            CheckMenuItem::new(&shown, enabled, (self.checked)(&label), None);
                        if !keys.is_empty() {
                            item.set_attributed_title(Some(&title(&shown, &keys, end)));
                        }
                        sub.append(&item)?;
                        self.acts
                            .insert(item.id().clone(), Act::Check(label.clone()));
                        self.checks.push((label, item));
                        *self.count += 1;
                    }
                }
            }
            Ok(())
        }
    }

    impl NativeMenu {
        /// Build the menu bar from Magic's menus and install it as the application's main
        /// menu. `checked` gives the state of the check items. Main thread, after
        /// `NSApplication` exists (the eframe app creator).
        pub fn install(
            menus: &[Menu],
            keys: &HashMap<String, String>,
            checked: &dyn Fn(&str) -> bool,
            ctx: &eframe::egui::Context,
        ) -> Result<NativeMenu, String> {
            if std::thread::current().name() != Some("main") {
                return Err("the native menu must be built on the main thread".into());
            }
            let err = |e: muda::Error| e.to_string();
            let menu = MudaMenu::new();
            let mut acts = HashMap::new();
            let mut checks = Vec::new();
            let mut count = 0;
            // the application menu
            let app = Submenu::new("rMagic", true);
            let quit = MenuItem::new(
                "Quit rMagic",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
            );
            acts.insert(quit.id().clone(), Act::Pick(Pick::Action("quit".into())));
            // About opens rMagic's own About window (icon, versions, licences)
            let about_item = MenuItem::new("About rMagic", true, None);
            acts.insert(
                about_item.id().clone(),
                Act::Pick(Pick::Action("about".into())),
            );
            app.append(&about_item).map_err(err)?;
            app.append(&PredefinedMenuItem::separator()).map_err(err)?;
            app.append(&PredefinedMenuItem::hide(Some("Hide rMagic")))
                .map_err(err)?;
            app.append(&PredefinedMenuItem::hide_others(None))
                .map_err(err)?;
            app.append(&PredefinedMenuItem::show_all(None))
                .map_err(err)?;
            app.append(&PredefinedMenuItem::separator()).map_err(err)?;
            app.append(&quit).map_err(err)?;
            menu.append(&app).map_err(err)?;
            // Magic's menus (wrapper.tcl)
            for (title, items) in plan(menus, keys) {
                let sub = Submenu::new(&title, true);
                let mut b = Build {
                    acts: &mut acts,
                    checks: &mut checks,
                    count: &mut count,
                    checked,
                };
                b.fill(&sub, items).map_err(err)?;
                menu.append(&sub).map_err(err)?;
            }
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            })));
            menu.init_for_nsapp();
            Ok(NativeMenu {
                _menu: menu,
                acts,
                checks,
                events: rx,
                count,
            })
        }

        /// What was chosen since the last call (check items: label and the new state).
        pub fn picks(&self) -> Vec<Pick> {
            let mut out = Vec::new();
            while let Ok(e) = self.events.try_recv() {
                match self.acts.get(&e.id) {
                    Some(Act::Pick(p)) => out.push(p.clone()),
                    Some(Act::Check(label)) => {
                        // the click already toggled the item
                        let on = self
                            .checks
                            .iter()
                            .find(|(l, _)| l == label)
                            .is_some_and(|(_, i)| i.is_checked());
                        out.push(Pick::Check(label.clone(), on));
                    }
                    None => {}
                }
            }
            out
        }

        /// Show the current state of the check items (they also change from the in-app
        /// side: closing the console, the netlist window, ...).
        pub fn sync_checks(&self, checked: &dyn Fn(&str) -> bool) {
            for (label, item) in &self.checks {
                let on = checked(label);
                if item.is_checked() != on {
                    item.set_checked(on);
                }
            }
        }
    }

    /// Dialogs, managers and the console are separate windows: stop macOS from merging
    /// them into the main window as tabs (it does in full screen, or with "Prefer tabs
    /// when opening documents" in System Settings).
    pub fn no_window_tabs() {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            objc2_app_kit::NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_has_every_menu_entry() {
        let menus = crate::menus::load();
        let keys = std::collections::HashMap::from([(
            "Options > 3D Display".to_string(),
            "Shift+F9".to_string(),
        )]);
        let p = plan(&menus, &keys);
        let titles: Vec<&str> = p.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(
            titles,
            ["File", "Edit", "Cell", "Window", "Layers", "Drc", "Options", "Help"]
        );
        let leaves: usize = p
            .iter()
            .filter(|(t, _)| t != "Help")
            .map(|(_, items)| items.iter().filter(|i| **i != PlanItem::Separator).count())
            .sum();
        assert_eq!(
            leaves, 86,
            "wrapper.tcl's 82 entries, its 6 grid sizes as one, + File ▸ Console, Export Window, MCP Server + Edit ▸ Select Layer + Drc ▸ Error List, Auto DRC + Options ▸ Theme, Box Style, Key Bindings"
        );
        // Console has Cmd+K; every entry is enabled (3D Display: the native 3D view)
        let file = &p[0].1;
        assert!(file.iter().any(|i| matches!(i,
            PlanItem::Command { label, cmd_key: Some('k'), .. } if label == "Console")));
        assert!(p[7].1.iter().any(|i| matches!(i,
            PlanItem::Sub(t, l) if t == "Tutorials" && l.len() == 11)));
        let opts = &p[6].1;
        assert!(opts.iter().any(|i| matches!(i,
            PlanItem::Check { shown, keys, enabled: true, .. }
                if shown == "3D Display" && keys == "Shift+F9")));
        // nothing greyed out (Window ▸ New / Clone / Close were, after P5-7 made them work)
        assert!(p.iter().flat_map(|(_, i)| i).all(|i| match i {
            PlanItem::Command { enabled, .. } | PlanItem::Check { enabled, .. } => *enabled,
            PlanItem::Separator | PlanItem::Sub(..) => true,
        }));
    }

    #[test]
    fn keys_line_up_clear_of_every_label() {
        // the longest label and the longest keys are on different items
        assert_eq!(keys_end(&[(50.0, 60.5), (120.0, 40.0), (90.0, 0.0)]), 205.0);
        assert_eq!(keys_end(&[]), GAP);
    }
}
