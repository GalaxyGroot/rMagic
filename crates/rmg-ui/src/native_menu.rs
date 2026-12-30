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
//! stay with the window: as native shortcuts they would also be taken while typing in the
//! console. The menu items have them only while a menu is open ([`macos::MenuKeys`]), so
//! macOS shows them in its own column. Native shortcuts at all times are only Cmd+K
//! (File ▸ Console) and the application menu's Cmd+Q (Quit, with the unsaved-cells check)
//! and Cmd+H.

use crate::menus::{tree, unavailable, Entry, Menu, Node, Pick};

/// The action of File ▸ Console.
const CONSOLE: &str = "window:console";

/// One item of the native menu plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanItem {
    /// A command: label, enabled, what it does.
    Command {
        /// label
        label: String,
        /// the option's keys in the layout window, shown while a menu is open (may be empty)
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
        /// the option's keys in the layout window, shown while a menu is open (may be empty)
        keys: String,
        /// enabled
        enabled: bool,
    },
    /// A separator.
    Separator,
    /// A submenu: title and items.
    Sub(String, Vec<PlanItem>),
}

/// A key as macOS menus write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuKey {
    /// the character, or AppKit's code of a function key (`NSF1FunctionKey`, ...)
    pub key: char,
    /// Control
    pub ctrl: bool,
    /// Option
    pub alt: bool,
    /// Shift
    pub shift: bool,
}

impl MenuKey {
    /// The text for the menu's key column: the arrow keys as words, not macOS's triangles.
    pub fn shown(&self) -> String {
        match self.key {
            '\u{F700}' => "Up".into(),
            '\u{F701}' => "Down".into(),
            '\u{F702}' => "Left".into(),
            '\u{F703}' => "Right".into(),
            c => c.to_string(),
        }
    }
}

/// The first key of a menu option's keys (`Shift+F1`, `s`, `Alt+Left, x`); None if macOS
/// menus cannot show it.
pub fn menu_key(keys: &str) -> Option<MenuKey> {
    let mut k = keys.split(", ").next().unwrap_or("");
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    loop {
        let (flag, rest) = if let Some(r) = k.strip_prefix("Ctrl+") {
            (&mut ctrl, r)
        } else if let Some(r) = k.strip_prefix("Alt+") {
            (&mut alt, r)
        } else if let Some(r) = k.strip_prefix("Shift+") {
            (&mut shift, r)
        } else {
            break;
        };
        if rest.is_empty() {
            return None;
        }
        *flag = true;
        k = rest;
    }
    let mut chars = k.chars();
    let key = match (chars.next(), chars.next()) {
        (Some(c), None) => {
            // alone, S is Shift+s; after Ctrl+ or Alt+, letters are always written large
            shift |= c.is_ascii_uppercase() && !ctrl && !alt;
            c.to_ascii_lowercase()
        }
        _ => match k {
            "Up" => '\u{F700}',
            "Down" => '\u{F701}',
            "Left" => '\u{F702}',
            "Right" => '\u{F703}',
            "Insert" => '\u{F727}',
            "Home" => '\u{F729}',
            "End" => '\u{F72B}',
            "Prior" | "Page_Up" => '\u{F72C}',
            "Next" | "Page_Down" => '\u{F72D}',
            "Delete" => '\u{7F}',
            "BackSpace" => '\u{8}',
            "Tab" => '\t',
            "Return" => '\r',
            "Esc" | "Escape" => '\u{1B}',
            "Space" => ' ',
            _ => {
                let n: u32 = k.strip_prefix('F')?.parse().ok()?;
                char::from_u32(0xF703 + n).filter(|_| (1..=35).contains(&n))?
            }
        },
    };
    Some(MenuKey {
        key,
        ctrl,
        alt,
        shift,
    })
}

/// A menu's title for the macOS menu bar. macOS adds its own items (Writing Tools, AutoFill,
/// Start Dictation, Emoji & Symbols) to a menu called "Edit", for typing text, and a wide
/// Search box to one called "Help"; the invisible character at the end keeps them out of
/// Magic's.
pub fn bar_title(title: &str) -> String {
    if title == "Edit" || title == "Help" {
        format!("{title}\u{200B}")
    } else {
        title.to_string()
    }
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
                // (the console's key on macOS is Cmd+K)
                keys: if action == CONSOLE {
                    String::new()
                } else {
                    key(label)
                },
                enabled: unavailable(action, label).is_none(),
                pick: if action.is_empty() {
                    Pick::Tcl(tcl.clone())
                } else {
                    Pick::Action(action.clone())
                },
                cmd_key: (action == CONSOLE).then_some('k'),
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
    use super::{bar_title, menu_key, plan, PlanItem};
    use crate::menus::{Menu, Pick};
    use block2::RcBlock;
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{
        CheckMenuItem, Menu as MudaMenu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSEventModifierFlags, NSMenu, NSMenuDidBeginTrackingNotification,
        NSMenuDidEndTrackingNotification, NSMenuItem,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
    use std::collections::HashMap;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::mpsc;

    /// What a native item does.
    enum Act {
        Pick(Pick),
        /// a check item: its label (the new state is read from the item)
        Check(String),
    }

    /// The installed menu bar (kept alive by the app).
    pub struct NativeMenu {
        _keys: MenuKeys,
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

    /// A menu item, and its key there while a menu is open.
    type KeyItem = (
        Retained<NSMenuItem>,
        Retained<NSString>,
        NSEventModifierFlags,
    );

    /// Shows the keys of the menu items: they get them when the menu bar opens and lose
    /// them when it closes, so macOS never takes a key typed in a window.
    pub struct MenuKeys {
        observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    }

    impl MenuKeys {
        /// Watch the menu bar for `items`.
        #[allow(unsafe_code)]
        fn new(items: Vec<KeyItem>) -> MenuKeys {
            let items = Rc::new(items);
            let center = NSNotificationCenter::defaultCenter();
            let watch = |name, open: bool| {
                let items = Rc::clone(&items);
                let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                    let none = NSString::new();
                    for (item, key, mods) in items.iter() {
                        item.setKeyEquivalent(if open { key } else { &none });
                        item.setKeyEquivalentModifierMask(if open {
                            *mods
                        } else {
                            NSEventModifierFlags::empty()
                        });
                    }
                });
                // SAFETY: no object is given. Without a queue the block runs on the thread
                // that posts the notification; AppKit posts these on the main thread, where
                // the block was made, so what it holds never changes thread.
                unsafe {
                    center.addObserverForName_object_queue_usingBlock(
                        Some(name),
                        None,
                        None,
                        &block,
                    )
                }
            };
            // SAFETY: constants of AppKit.
            let (begin, end) = unsafe {
                (
                    NSMenuDidBeginTrackingNotification,
                    NSMenuDidEndTrackingNotification,
                )
            };
            MenuKeys {
                observers: vec![watch(begin, true), watch(end, false)],
            }
        }
    }

    impl Drop for MenuKeys {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            let center = NSNotificationCenter::defaultCenter();
            for o in &self.observers {
                // SAFETY: `o` is what adding the observer returned.
                unsafe { center.removeObserver(o.as_ref()) };
            }
        }
    }

    /// Item `i` of `menu` (AppKit raises an exception when asked for one past the end).
    fn item_at(menu: &NSMenu, i: usize) -> Option<Retained<NSMenuItem>> {
        let i = isize::try_from(i).ok()?;
        (i < menu.numberOfItems())
            .then(|| menu.itemAtIndex(i))
            .flatten()
    }

    /// The items of `menu` that have keys in `items`, the plan it was built from.
    fn key_items(menu: &NSMenu, items: &[PlanItem], out: &mut Vec<KeyItem>) {
        for (i, plan) in items.iter().enumerate() {
            let Some(item) = item_at(menu, i) else {
                return;
            };
            let keys = match plan {
                PlanItem::Command { keys, .. } | PlanItem::Check { keys, .. } => keys,
                PlanItem::Sub(_, inner) => {
                    if let Some(sub) = item.submenu() {
                        key_items(&sub, inner, out);
                    }
                    continue;
                }
                PlanItem::Separator => continue,
            };
            let Some(k) = menu_key(keys) else { continue };
            let mut mods = NSEventModifierFlags::empty();
            mods.set(NSEventModifierFlags::Control, k.ctrl);
            mods.set(NSEventModifierFlags::Option, k.alt);
            mods.set(NSEventModifierFlags::Shift, k.shift);
            out.push((item, NSString::from_str(&k.shown()), mods));
        }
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
                        enabled,
                        pick,
                        cmd_key,
                        ..
                    } => {
                        let acc = cmd_key
                            .and_then(code)
                            .map(|c| Accelerator::new(Modifiers::META, c));
                        let item = MenuItem::new(&label, enabled, acc);
                        sub.append(&item)?;
                        self.acts.insert(item.id().clone(), Act::Pick(pick));
                        *self.count += 1;
                    }
                    PlanItem::Check {
                        label,
                        shown,
                        enabled,
                        ..
                    } => {
                        let item =
                            CheckMenuItem::new(&shown, enabled, (self.checked)(&label), None);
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
            let plan = plan(menus, keys);
            for (title, items) in &plan {
                let sub = Submenu::new(bar_title(title), true);
                let mut b = Build {
                    acts: &mut acts,
                    checks: &mut checks,
                    count: &mut count,
                    checked,
                };
                b.fill(&sub, items.clone()).map_err(err)?;
                menu.append(&sub).map_err(err)?;
            }
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            })));
            menu.init_for_nsapp();
            let mut with_keys = Vec::new();
            let bar = MainThreadMarker::new()
                .and_then(|mtm| NSApplication::sharedApplication(mtm).mainMenu());
            if let Some(bar) = bar {
                // (after the application menu)
                for ((_, items), at) in plan.iter().zip(1..) {
                    if let Some(sub) = item_at(&bar, at).and_then(|i| i.submenu()) {
                        key_items(&sub, items, &mut with_keys);
                    }
                }
            }
            Ok(NativeMenu {
                _keys: MenuKeys::new(with_keys),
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
    fn every_default_key_can_be_shown() {
        let menus = crate::menus::load();
        let keys =
            |text: &str| menu_key(text).map(|k| (k.key, [k.ctrl, k.alt, k.shift].map(u8::from)));
        assert_eq!(keys("Shift+F1"), Some(('\u{F704}', [0, 0, 1])));
        assert_eq!(keys("Ctrl+F12"), Some(('\u{F70F}', [1, 0, 0])));
        assert_eq!(keys("s"), Some(('s', [0, 0, 0])));
        assert_eq!(keys("S"), Some(('s', [0, 0, 1])));
        assert_eq!(keys("Alt+S"), Some(('s', [0, 1, 0])));
        assert_eq!(keys("Alt+Shift+Left, q"), Some(('\u{F702}', [0, 1, 1])));
        let shown = |text: &str| menu_key(text).map(|k| k.shown());
        assert_eq!(shown("Alt+Right").as_deref(), Some("Right"));
        assert_eq!(shown("Alt+Shift+Up").as_deref(), Some("Up"));
        assert_eq!(shown("S").as_deref(), Some("s"));
        assert_eq!(keys(",, ."), Some((',', [0, 0, 0])));
        assert_eq!(keys("Ctrl++"), Some(('+', [1, 0, 0])));
        for bad in ["", "Ctrl+", "Caps+A", "F0", "F36", "Button1"] {
            assert_eq!(keys(bad), None, "{bad}");
        }
        for line in include_str!("keybindings_default.tcl").lines() {
            let Some(l) = line.strip_prefix("::rmg::kb_menu_key ") else {
                continue;
            };
            let key = l.split(' ').next().unwrap_or("");
            let text = crate::keybind::pretty(key);
            assert!(menu_key(&text).is_some(), "{text}");
        }
        // the console shows one key: Cmd+K
        let all =
            std::collections::HashMap::from([("File > Console".to_string(), "Ctrl+K".to_string())]);
        assert!(plan(&menus, &all)[0].1.iter().any(|i| matches!(i,
            PlanItem::Command { label, keys, cmd_key: Some('k'), .. }
                if label == "Console" && keys.is_empty())));
    }
}
