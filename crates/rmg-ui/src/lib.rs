// SPDX-License-Identifier: MIT
//! rMagic's native front end (docs/spec/06-front-end.md), P5-1: the main window.
//!
//! Magic runs on its own thread with rMagic's display driver; after every request and on
//! a 30 ms tick that thread copies the changed pixels of each Magic window into a shared
//! [`rmg_driver::Frame`]. This UI thread uploads only the changed rectangle to the GPU
//! texture and shows it. Resizing the window reframes Magic's window to the new size in
//! physical pixels (sharp on HiDPI screens).
// (allowed only for the keys in the macOS menu, in `native_menu::macos`)
#![deny(unsafe_code)]

mod boxstyle;
mod console;
mod dialogs;
mod drchelp;
mod export;
mod filedialog;
mod form;
pub mod gds;
mod gdsfile;
mod gdslog;
mod gencell;
pub mod help;
pub mod icon;
mod input;
pub mod keybind;
mod logo;
pub mod managers;
pub mod menus;
// (elsewhere only its tests use the plan)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod native_menu;
mod palette;
mod replay;
mod stack;
mod theme;
pub mod tkshim;
pub mod toolwins;
pub mod view3d;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui;
use rmg_core::Magic;
use rmg_driver::Frame;

type Frames = Arc<Mutex<HashMap<i32, Frame>>>;

/// Start rMagic's GUI with magic's command-line arguments (without the program name),
/// e.g. `["-T", "scmos", "tut11a"]`, and its MCP server on port `mcp_serve` (0: the system
/// chooses) if given. Returns when the window is closed.
pub fn run(args: &[String], mcp_serve: Option<u16>) -> Result<(), String> {
    let (w, h) = (1200.0_f32, 800.0_f32);
    rmg_driver::install_with_screen(2400, 1600);
    let frames: Frames = Arc::new(Mutex::new(HashMap::new()));
    let pub_frames = frames.clone();
    let idle = Box::new(move || {
        let Ok(mut f) = pub_frames.lock() else { return };
        let ids = rmg_driver::window_ids();
        // windows Magic closed disappear from the UI
        f.retain(|k, _| ids.contains(k));
        for wid in ids {
            rmg_driver::copy_frame(wid, f.entry(wid).or_default());
        }
    });
    // the console is shown unless -noconsole is given, as Magic opens tkcon
    let show_console = !args.iter().any(|a| a == "-noconsole");
    let mut argv: Vec<&str> = vec!["-d", "RMG", "-noconsole"];
    argv.extend(
        args.iter()
            .map(String::as_str)
            .filter(|a| *a != "-noconsole"),
    );
    let magic = Magic::start_with_idle(&argv, idle).map_err(|e| e.to_string())?;
    // the UI draws its own frame: no caption, scroll bars or border in Magic's window.
    // These settings only apply to new windows, so open a fresh layout window, show the
    // cell from the command line in it, and close the original.
    let r = magic
        .eval(
            "windowcaption off; windowscrollbars off; windowborder off; \
             set rmg_cell [cellname list window]; set rmg_old [windownames all]; \
             specialopen 0 0 1200 800 layout; \
             foreach rmg_o $rmg_old { catch {closewindow $rmg_o} }; \
             if {$rmg_cell ne {} && $rmg_cell ne {(UNNAMED)}} { load $rmg_cell; select top cell; view; select clear }; \
             lindex [windownames layout] 0",
        )
        .map_err(|e| e.to_string())?;
    let wid = r.result.trim().parse::<i32>().unwrap_or(-1);
    magic.log_output(true);
    magic.background_drc(true);
    managers::install_procs(&magic);
    tkshim::install(&magic);
    let mut console = console::Console::new(show_console);
    // Magic's `version` prints "Version 8.3 revision 717. ..." instead of returning it
    let printed = magic.ask("version").map(|r| r.stdout).unwrap_or_default();
    let words: Vec<&str> = printed.split_whitespace().collect();
    let magic_v = match (words.get(1), words.get(3)) {
        (Some(v), Some(rev)) => format!("{v}.{}", rev.trim_end_matches('.')),
        _ => "?".to_string(),
    };
    let tcl_v = magic
        .ask("info patchlevel")
        .map(|r| r.result)
        .unwrap_or_default();
    let _ = magic.take_output(); // the version query's own print
    let version = format!(
        "rMagic {} (Magic {magic_v}, Tcl {})",
        env!("CARGO_PKG_VERSION"),
        tcl_v.trim(),
    );
    logo::print(&version);
    // what Magic printed while starting (technology, .magicrc, the cell), as tkcon
    console.printed(&magic.startup.stdout);
    if !magic.startup.stderr.is_empty() {
        console.push(console::Kind::Err, &magic.startup.stderr);
    }
    // the user's key bindings (Options ▸ Key Bindings), over Magic's
    if let Some(e) = keybind::load_user(&magic) {
        console.push(console::Kind::Err, &format!("key bindings: {e}\n"));
    }
    // last, or those messages would push it out of sight
    console.logo();
    console.push(
        console::Kind::Out,
        &format!(
            "\n{version}\nType Magic or Tcl commands here; ':' in the layout starts a command.\n\n"
        ),
    );
    let mut app = App {
        magic,
        frames,
        main: View::new(wid, "layout"),
        extra: Vec::new(),
        active: wid,
        sizes: HashMap::new(),
        motion_wins: Vec::new(),
        fitted: Fitting::default(),
        gencell: gencell::Gencell::default(),
        form: form::Form::default(),
        maze: toolwins::Maze::default(),
        techbuilder: toolwins::TechBuilder::default(),
        keybind: keybind::KeyBindings::default(),
        box_style: boxstyle::BoxStyle::load(),
        box_window: boxstyle::BoxStyleWindow::default(),
        export: export::ExportWindow::default(),
        gds_write: gds::WriteGds::default(),
        gds_read: gds::ReadGds::default(),
        gds_log: None,
        mcp: None,
        view3d: view3d::View3d::default(),
        palette_tech: String::new(),
        mcp_window: false,
        mcp_error: String::new(),
        base_menus: menus::load(),
        kb_list: String::new(),
        menu_keys: HashMap::new(),
        menu_texts: HashMap::new(),
        user_menu_gen: String::new(),
        finder: help::Finder::default(),
        quickstart: std::env::var_os("RMG_UI_SCREENSHOT").is_none()
            && std::env::var_os("RMG_UI_EVENTS").is_none()
            && help::first_start(),
        about: false,
        about_tex: None,
        #[cfg(target_os = "macos")]
        native: None,
        last_motion: None,
        wheel_acc: (0.0, 0.0),
        shot: std::env::var_os("RMG_UI_SCREENSHOT").map(std::path::PathBuf::from),
        shot_img: Arc::new(Mutex::new(None)),
        frame_nr: 0,
        shot_saved: false,
        replay: replay_from_env(),
        drc: (String::from("idle"), 0),
        cursor_text: None,
        last_input: None,
        status_dirty: true,
        pace: Pace::default(),
        canvas: None,
        menus: menus::load(),
        checks: HashMap::from([
            ("Toolbar".to_string(), true),
            ("Window Command Entry".to_string(), show_console),
        ]),
        console,
        managers: managers::Managers::default(),
        dialog: None,
        message: String::new(),
        palette: {
            // RMG_UI_PALETTE (tests): start in that layout and order
            // RMG_UI_PALETTE=list|grid[-az|-za] (tests)
            let v = std::env::var("RMG_UI_PALETTE").unwrap_or_default();
            let mode = if v.starts_with("grid") {
                palette::Mode::Grid
            } else {
                palette::Mode::List
            };
            let group = v.contains("group");
            let sort = if v.ends_with("-az") {
                palette::Sort::AZ
            } else if v.ends_with("-za") {
                palette::Sort::ZA
            } else {
                palette::Sort::Tech
            };
            palette::Palette {
                show: true,
                mode,
                sort,
                group,
                ..Default::default()
            }
        },
    };
    if let Some(port) = mcp_serve {
        app.serve_mcp(port);
    }
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([w, h])
            .with_title("rMagic")
            .with_icon(icon::data()),
        ..Default::default()
    };
    eframe::run_native(
        "rMagic",
        native,
        Box::new(move |cc| {
            // screenshot mode: eframe (glow) cannot capture a second native window, so the
            // console is drawn inside the main window (same UI code) to appear in the shot
            // (RMG_UI_NOEMBED=1 keeps real windows: then only the main one is captured)
            if app.shot.is_some() && std::env::var_os("RMG_UI_NOEMBED").is_none() {
                cc.egui_ctx.set_embed_viewports(true);
            }
            let mut app = app;
            app.set_theme(&cc.egui_ctx, theme::load());
            app.init_native_menu(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string())
}

/// One Magic window shown by the UI.
struct View {
    /// Magic window id (also its name for `closewindow`)
    wid: i32,
    /// Magic client: "layout" windows get menus, palette and status bar (as Tk's wrapper
    /// frames); "netlist", "color", ... only Magic's drawing
    client: String,
    tex: Option<egui::TextureHandle>,
    /// size last sent to Magic (physical pixels)
    sent: (i32, i32),
    title: String,
    /// status bar (wrapper.tcl's title bar): caption, and the box position
    caption: String,
    boxtext: String,
    /// Magic's box, as [`Frame::tool_box`]
    tool_box: Option<[i32; 4]>,
}

impl Default for View {
    /// "no window" (wid -1, no client): also the placeholder while a view is drawn
    fn default() -> View {
        View {
            wid: -1,
            client: String::new(),
            tex: None,
            sent: (0, 0),
            title: String::new(),
            caption: String::new(),
            boxtext: String::new(),
            tool_box: None,
        }
    }
}

impl View {
    fn new(wid: i32, client: &str) -> View {
        View {
            wid,
            client: client.to_string(),
            ..Default::default()
        }
    }
    fn is_layout(&self) -> bool {
        self.client == "layout"
    }
}

struct App {
    magic: Magic,
    frames: Frames,
    /// the main layout window (the root native window)
    main: View,
    /// further Magic windows, each in its own native window (P5-7)
    extra: Vec<View>,
    /// the window that menus, palette and managers act on: the one used last (Tk: the
    /// wrapper frame whose menu was used; managers: "Target window: default")
    active: i32,
    /// size of each window in physical pixels (as last sent to Magic)
    sizes: HashMap<i32, (i32, i32)>,
    /// tool windows being fitted to their contents (frames done), by window id
    fitted: Fitting,
    /// the toolkit's device parameter dialog (P6-2)
    gencell: gencell::Gencell,
    /// the settings of a layout tool (runtime/magic/scripts)
    form: form::Form,
    /// the maze router helper (mazeroute.tcl, P6-3)
    maze: toolwins::Maze,
    /// the technology builder prototype (techbuilder.tcl, P6-3)
    techbuilder: toolwins::TechBuilder,
    /// Options ▸ Key Bindings
    keybind: keybind::KeyBindings,
    /// the outline of Magic's box, and Options ▸ Box Style
    box_style: boxstyle::BoxStyle,
    box_window: boxstyle::BoxStyleWindow,
    /// File ▸ Export Window
    export: export::ExportWindow,
    /// File ▸ Write GDS, Read GDS
    gds_write: gds::WriteGds,
    gds_read: gds::ReadGds,
    /// the log shown: its path and lines
    gds_log: Option<(String, Vec<String>)>,
    /// the 3D view (Options ▸ 3D Display): native replacement of Magic's OpenGL wind3d
    view3d: view3d::View3d,
    /// file of the technology whose layers the palette shows
    palette_tech: String,
    /// the local MCP server (File ▸ MCP Server, P8), off until started
    mcp: Option<rmg_mcp::tcp::TcpServer>,
    mcp_window: bool,
    mcp_error: String,
    /// Magic's menus (wrapper.tcl) before scripts / PDKs added theirs, and the change
    /// counter of the added ones (`::rmg::um(gen)`)
    base_menus: Vec<menus::Menu>,
    /// the current tool's bindings (`::rmg::kb_list`), from which:
    kb_list: String,
    /// key name -> menu option it runs
    menu_keys: HashMap<String, String>,
    /// menu option -> its keys, as the menus show them
    menu_texts: HashMap<String, String>,
    user_menu_gen: String,
    /// Help ▸ Find Command
    finder: help::Finder,
    /// Help ▸ Quick Start is open
    quickstart: bool,
    /// the About window is open; its icon texture
    about: bool,
    about_tex: Option<egui::TextureHandle>,
    /// the macOS menu bar (None elsewhere, or if it could not be installed: then every
    /// layout window draws its own menu bar)
    #[cfg(target_os = "macos")]
    native: Option<native_menu::macos::NativeMenu>,
    /// windows with a Tk-style `<Motion>` script (tools.tcl wiring / pick drag)
    motion_wins: Vec<i32>,
    /// wheel / trackpad motion not yet a whole tick (lines: x, y)
    wheel_acc: (f32, f32),
    /// last pointer position sent as a motion event (wid, x, y)
    last_motion: Option<(i32, i32, i32)>,
    /// RMG_UI_SCREENSHOT: save a screenshot of the window here after it settles, then quit
    shot: Option<std::path::PathBuf>,
    shot_img: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    frame_nr: u64,
    /// screenshot mode: saved
    shot_saved: bool,
    /// background DRC: state (busy / idle / off) and error count (magic::drcstate)
    drc: (String, u32),
    /// pointer position text over a layout window (wrapper.tcl cursorview): window, pixel, text
    cursor_text: Option<(i32, (i32, i32), String)>,
    /// where the last click, key or wheel tick in a layout window was: window, pixel
    last_input: Option<(i32, (i32, i32))>,
    /// read the status bar again next frame (after input)
    status_dirty: bool,
    /// when to draw the next frame
    pace: Pace,
    /// RMG_UI_EVENTS: an input replay script running (GUI checks)
    replay: Option<replay::Runner>,
    /// the main layout canvas: window id, rectangle (points), size in pixels
    canvas: Option<(i32, egui::Rect, i32, i32)>,
    /// Magic's menus (wrapper.tcl) and the state of their check buttons
    menus: Vec<menus::Menu>,
    checks: HashMap<String, bool>,
    /// open dialog, if any (no input goes to Magic meanwhile)
    dialog: Option<dialogs::Dialog>,
    /// last message for the status bar (result or error of a menu command)
    message: String,
    /// the layer palette (Magic's toolbar)
    palette: palette::Palette,
    /// the console (tkcon replacement)
    console: console::Console,
    /// cell / DRC / library / tech managers, text helper, reorder dialog
    managers: managers::Managers,
}

impl App {
    /// Upload what changed in window `v` to its texture; false if nothing did.
    fn upload(frames: &Frames, ctx: &egui::Context, v: &mut View) -> bool {
        let Ok(mut frames) = frames.lock() else {
            return false;
        };
        let Some(f) = frames.get_mut(&v.wid) else {
            return false;
        };
        v.tool_box = f.tool_box;
        let Some((x0, y0, x1, y1)) = f.dirty.take() else {
            return false;
        };
        if f.w == 0 || f.h == 0 {
            return false;
        }
        match &mut v.tex {
            Some(t) if t.resolution() == [f.w, f.h] => {
                let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
                let mut part = Vec::with_capacity(w * h * 3);
                for y in y0..=y1 {
                    part.extend_from_slice(&f.rgb[(y * f.w + x0) * 3..(y * f.w + x1 + 1) * 3]);
                }
                t.set_partial(
                    [x0, y0],
                    egui::ColorImage::from_rgb([w, h], &part),
                    egui::TextureOptions::NEAREST,
                );
            }
            _ => {
                v.tex = Some(ctx.load_texture(
                    format!("magic-window-{}", v.wid),
                    egui::ColorImage::from_rgb([f.w, f.h], &f.rgb),
                    egui::TextureOptions::NEAREST,
                ))
            }
        }
        true
    }
}

impl App {
    /// Turn this frame's mouse and keyboard events into Magic input events
    /// (docs/spec/05-graphics-driver.md: Magic's own macros decide what they do).
    fn handle_input(
        &mut self,
        ctx: &egui::Context,
        wid: i32,
        rect: egui::Rect,
        ph: i32,
        canvas_hovered: bool,
    ) {
        let keys_ok = canvas_hovered && !ctx.egui_wants_keyboard_input();
        let ppp = ctx.pixels_per_point();
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let to_magic = |p: egui::Pos2| -> (i32, i32) {
            let x = ((p.x - rect.min.x) * ppp).round() as i32;
            let y = ((p.y - rect.min.y) * ppp).round() as i32;
            (x, ph - y) // grXtransY: allArea.r_ytop - y
        };
        let mut presses: Vec<(i32, (i32, i32))> = Vec::new();
        let mut ticks: Vec<(input::Tick, egui::Modifiers, (i32, i32))> = Vec::new();
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } if rect.contains(pos) && canvas_hovered => {
                    if let Some(k) = input::button(button, modifiers) {
                        presses.push((k, to_magic(pos)));
                    }
                }
                egui::Event::MouseWheel { .. } if !canvas_hovered => {}
                egui::Event::MouseWheel {
                    delta,
                    unit,
                    modifiers,
                    ..
                } => {
                    if let Some(p) = hover.filter(|p| rect.contains(*p)) {
                        for t in
                            input::wheel_ticks(&mut self.wheel_acc, delta, unit, modifiers.shift)
                        {
                            ticks.push((t, modifiers, to_magic(p)));
                        }
                    }
                }
                egui::Event::Text(_) if !keys_ok => {}
                egui::Event::Text(t) => {
                    let mods = ctx.input(|i| i.modifiers);
                    if mods.ctrl || mods.alt || mods.mac_cmd {
                        continue;
                    }
                    if let Some(p) = hover.filter(|p| rect.contains(*p)) {
                        for c in t.chars() {
                            if let Some(k) = input::text_char(c) {
                                presses.push((k, to_magic(p)));
                            }
                        }
                    }
                }
                // keys of menu options work wherever the pointer is in the window
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !keys_ok && !ctx.egui_wants_keyboard_input() && self.dialog.is_none() => {
                    let path = input::key(key, modifiers)
                        .and_then(|k| {
                            let name = self.magic.run(move || rmg_sys::driver::macro_name(k));
                            name.ok()
                        })
                        .and_then(|name| self.menu_keys.get(&name).cloned());
                    if let Some(p) = path {
                        self.active = wid;
                        self.menu_path(ctx, &p);
                    }
                }
                egui::Event::Key { .. } if !keys_ok => {}
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if modifiers.mac_cmd && key == egui::Key::Q {
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Close,
                        );
                        continue;
                    }
                    if let Some(p) = hover.filter(|p| rect.contains(*p)) {
                        if let Some(k) = input::key(key, modifiers) {
                            presses.push((k, to_magic(p)));
                        }
                    }
                }
                egui::Event::Cut | egui::Event::Copy | egui::Event::Paste(_) if keys_ok => {
                    let mods = ctx.input(|i| i.modifiers);
                    if let Some(p) = hover.filter(|p| rect.contains(*p)) {
                        if let Some(k) = input::clipboard(&ev, mods) {
                            presses.push((k, to_magic(p)));
                        }
                    }
                }
                _ => {}
            }
        }
        // pointer motion: run the window's <Motion> script (tools.tcl), as Tk does
        if self.motion_wins.contains(&wid) {
            if let Some(p) = hover.filter(|p| rect.contains(*p)) {
                let (x, y) = to_magic(p);
                if self.last_motion != Some((wid, x, y)) {
                    self.last_motion = Some((wid, x, y));
                    tkshim::motion(&self.magic, wid, x, y);
                }
            }
        }
        // the pointer position in the status bar (wrapper.tcl cursorview)
        match hover.filter(|p| rect.contains(*p) && canvas_hovered) {
            Some(p) => {
                let px = to_magic(p);
                if self.cursor_text.as_ref().map(|c| (c.0, c.1)) != Some((wid, px)) {
                    let _ = self
                        .magic
                        .run(move || rmg_driver::set_point(wid, px.0, px.1));
                    let t = self
                        .magic
                        .ask("::rmg::cursortext")
                        .ok()
                        .filter(|r| r.ok())
                        .map(|r| r.result)
                        .unwrap_or_default();
                    self.cursor_text = Some((wid, px, t));
                }
            }
            None => {
                if self.cursor_text.as_ref().is_some_and(|c| c.0 == wid) {
                    self.cursor_text = None;
                }
            }
        }
        if let Some(at) = presses
            .last()
            .map(|p| p.1)
            .or_else(|| ticks.last().map(|t| t.2))
        {
            self.status_dirty = true;
            self.last_input = Some((wid, at));
        }
        // tell Magic input is waiting, so it can cut a long redisplay short (EventPending)
        if !ticks.is_empty() || !presses.is_empty() {
            rmg_driver::set_input_pending(true);
        }
        // wheel / trackpad ticks: the tool's Button4/Button5 macro if it has one (pick,
        // netlist, wiring tools), else scroll (or zoom with Cmd/Ctrl) as tools.tcl does
        if !ticks.is_empty() {
            self.active = wid;
            let cmds = self
                .magic
                .run(move || {
                    let mut cmds = Vec::new();
                    for (t, mods, (x, y)) in ticks {
                        let zoom = mods.command || mods.ctrl;
                        if let input::Tick::Vertical(up) = t {
                            let k = input::wheel(up, mods);
                            if !zoom && rmg_driver::has_macro(wid, k) {
                                rmg_driver::input(wid, k, x, y);
                                continue;
                            }
                        }
                        rmg_driver::set_point(wid, x, y);
                        cmds.push(input::tick_command(t, zoom));
                    }
                    cmds
                })
                .unwrap_or_default();
            for c in cmds {
                let _ = self.magic.eval(c);
            }
            rmg_driver::set_input_pending(false);
        }
        if presses.is_empty() {
            return;
        }
        self.active = wid;
        let interactive = self.magic.run(move || {
            let mut last = None;
            for (k, (x, y)) in presses {
                if let rmg_driver::Input::Interactive(t) = rmg_driver::input(wid, k, x, y) {
                    // keys after an interactive macro go to the console, not to Magic
                    last = Some((t, x, y));
                    break;
                }
            }
            last
        });
        self.motion_wins = tkshim::motion_windows(&self.magic);
        self.managers.after_input(&self.magic);
        self.menu_requests(ctx);
        if let Ok(Some((text, x, y))) = interactive {
            self.console
                .interactive(&text, console::Point { wid, x, y });
            self.checks.insert("Window Command Entry".into(), true);
        }
    }

    /// Send a Tcl script to Magic and show its error (if any) in the status bar.
    fn run_tcl(&mut self, tcl: &str) {
        self.run_tcl_at(tcl, None);
    }

    /// The middle of Magic's box in the active window (window pixels, y up), if in view.
    fn box_point(&self) -> Option<(i32, i32)> {
        let wid = self.active;
        let v = std::iter::once(&self.main)
            .chain(&self.extra)
            .find(|v| v.wid == wid)?;
        let [x0, y0, x1, y1] = v.tool_box?;
        let (w, h) = self.sizes.get(&wid).copied()?;
        let (x, y) = ((x0 + x1) / 2, h - (y0 + y1) / 2);
        ((0..w).contains(&x) && (0..h).contains(&y)).then_some((x, y))
    }

    /// Run Tcl with Magic's pointer at `at` of the active window (`None`: its middle).
    fn run_tcl_at(&mut self, tcl: &str, at: Option<(i32, i32)>) {
        self.status_dirty = true;
        self.point_at_active();
        if let Some((x, y)) = at {
            let wid = self.active;
            let _ = self.magic.run(move || rmg_driver::set_point(wid, x, y));
        }
        let wid = self.active;
        // %W = the window (as in Magic's Tk macros and tools.tcl callbacks)
        let tcl = tcl.replace("%W", &wid.to_string());
        let tcl = tcl.as_str();
        let r = self.magic.eval(tcl);
        let req = self
            .magic
            .ask("lindex [::rmg::take_filereq] 0")
            .map(|r| r.result)
            .unwrap_or_default();
        self.file_request(req.trim());
        self.motion_wins = tkshim::motion_windows(&self.magic);
        self.managers.after_command(&self.magic, tcl);
        match r {
            Ok(r) if r.ok() => self.message = r.result.trim().chars().take(120).collect(),
            Ok(r) => self.message = format!("error: {}", r.result.trim()),
            Err(e) => self.message = format!("error: {e}"),
        }
    }

    /// Put Magic's pointer in the active window, for commands that look under it: as the Tk
    /// menus and managers send commands to their layout window.
    fn point_at_active(&self) {
        let wid = self.active;
        let (w, h) = self.sizes.get(&wid).copied().unwrap_or((0, 0));
        let (x, y) = (w / 2, h / 2);
        let _ = self.magic.run(move || rmg_driver::set_point(wid, x, y));
    }

    /// File ▸ Write GDS and Read GDS (gds.rs), in their own windows.
    fn gds_windows(&mut self, ctx: &egui::Context) {
        if self.gds_write.open {
            let (w, magic) = (&mut self.gds_write, &self.magic);
            let before = w.shape();
            let mut press = None;
            let fit = Fit::Content;
            if show_window(ctx, "gds-write", "Write GDS", fit, &mut self.fitted, |ui| {
                press = w.ui(ui, magic)
            }) {
                press = Some(gds::Press::Close);
            }
            match press {
                Some(gds::Press::Browse) => {
                    let path = std::path::PathBuf::from(&self.gds_write.file);
                    if let Some(p) = pick_file(dialogs::FileKind::SaveGds, &path) {
                        self.gds_write.set_file(&p);
                    }
                }
                Some(gds::Press::Go) => self.gds_go(true),
                Some(gds::Press::ShowLog) => self.show_gds_log(ctx, true),
                Some(gds::Press::Close) => self.gds_write.open = false,
                None => {}
            }
            if self.gds_write.shape() != before {
                self.fitted.frames.remove("gds-write"); // size it again
            }
        }
        if self.gds_read.open {
            let (w, magic) = (&mut self.gds_read, &self.magic);
            let before = w.shape();
            let mut press = None;
            let fit = Fit::Content;
            if show_window(ctx, "gds-read", "Read GDS", fit, &mut self.fitted, |ui| {
                press = w.ui(ui, magic)
            }) {
                press = Some(gds::Press::Close);
            }
            match press {
                Some(gds::Press::Browse) => {
                    let path = std::path::PathBuf::from(&self.gds_read.file);
                    if let Some(p) = pick_file(dialogs::FileKind::OpenGds, &path) {
                        self.gds_read.set_file(&p);
                    }
                }
                Some(gds::Press::Go) => self.gds_go(false),
                Some(gds::Press::Close) => self.gds_read.open = false,
                Some(gds::Press::ShowLog) => self.show_gds_log(ctx, false),
                None => {}
            }
            if self.gds_read.shape() != before {
                self.fitted.frames.remove("gds-read");
            }
        }
    }

    /// Open the log of the last write or read in a window.
    fn show_gds_log(&mut self, ctx: &egui::Context, write: bool) {
        let file = if write {
            self.gds_write.log_file()
        } else {
            self.gds_read.log_file()
        };
        let Some(file) = file else { return };
        match std::fs::read(file) {
            Ok(text) => {
                let text = String::from_utf8_lossy(&text);
                let lines = text.lines().map(String::from).collect();
                self.gds_log = Some((file.display().to_string(), lines));
                focus_window(ctx, "gds-log");
            }
            Err(e) => self.message = format!("error: {}: {e}", file.display()),
        }
    }

    fn gds_log_window(&mut self, ctx: &egui::Context) {
        let Some((path, lines)) = &self.gds_log else {
            return;
        };
        let fit = Fit::Fill([720.0, 480.0]);
        let closed = show_window(ctx, "gds-log", "GDS log", fit, &mut self.fitted, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(lines.join("\n"));
                }
                ui.add(egui::Label::new(path).truncate());
            });
            ui.separator();
            let height = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show_rows(ui, height, lines.len(), |ui, rows| {
                    for l in lines.get(rows).unwrap_or_default() {
                        let l = egui::RichText::new(l).monospace();
                        ui.add(egui::Label::new(l).extend());
                    }
                });
        });
        if closed {
            self.gds_log = None;
        }
    }

    /// Write or read the GDS file of the window.
    fn gds_go(&mut self, write: bool) {
        self.point_at_active();
        self.status_dirty = true;
        self.message = if write {
            let drc = (self.drc.0.as_str(), self.drc.1);
            self.gds_write.write(&self.magic, self.active, drc)
        } else {
            self.gds_read.read(&self.magic)
        };
        // the managers show the new cells and the style
        self.managers.after_command(&self.magic, "gds; cif; load");
    }

    /// Number of Magic layout windows (from Magic's window list, not the views: a view
    /// is taken out of `self` while it is drawn).
    fn layout_count(&self) -> usize {
        self.frames
            .lock()
            .map(|f| f.values().filter(|f| f.client == "layout").count())
            .unwrap_or(0)
    }

    /// Choose the menu option at `path` ("File > Open...").
    fn menu_path(&mut self, ctx: &egui::Context, path: &str) {
        let Some(p) = menus::find(&self.menus, &self.checks, path) else {
            self.message = format!("error: there is no menu option \"{path}\"");
            return;
        };
        if let menus::Pick::Check(label, on) = &p {
            self.checks.insert(label.clone(), *on);
        }
        self.menu_pick(ctx, p);
    }

    /// Choose the menu options a key or a script asked for (`::rmg::menu`).
    fn menu_requests(&mut self, ctx: &egui::Context) {
        let paths = self
            .magic
            .ask("::rmg::take_menureq")
            .ok()
            .filter(|r| r.ok())
            .map(|r| r.result)
            .unwrap_or_default();
        for p in paths.split('\x1f').filter(|p| !p.is_empty()) {
            if let Some(request) = p.strip_prefix("history ") {
                self.console.history_request(request);
            } else if p.starts_with("keybindings ") {
                // the `keybindings` command loaded or reset them
                self.keybind.changed_by_command(&self.magic, &self.menus);
                self.update_menu_keys(ctx);
            } else {
                self.menu_path(ctx, p);
            }
        }
    }

    /// The keys shown in the menus follow the bindings of the tool in use.
    fn update_menu_keys(&mut self, ctx: &egui::Context) {
        let list = self
            .magic
            .ask("::rmg::kb_list [expr {[info exists ::Opts(tool)] ? $::Opts(tool) : {box}}]")
            .ok()
            .filter(|r| r.ok())
            .map(|r| r.result)
            .unwrap_or_default();
        if list == self.kb_list {
            return;
        }
        self.menu_keys = keybind::menu_keys(&list);
        let texts = keybind::menu_texts(&self.menus, &list);
        self.kb_list = list;
        if texts != self.menu_texts {
            self.menu_texts = texts;
            #[cfg(target_os = "macos")]
            if self.native.is_some() {
                self.native = None;
                self.init_native_menu(ctx);
            }
        }
        let _ = ctx;
    }

    /// Light or dark windows, and the check marks of Options ▸ Theme.
    fn set_theme(&mut self, ctx: &egui::Context, theme: egui::ThemePreference) {
        ctx.set_theme(theme);
        for (label, _, t) in theme::THEMES {
            self.checks.insert(label.into(), t == theme);
        }
    }

    /// A menu entry was chosen.
    fn menu_pick(&mut self, ctx: &egui::Context, p: menus::Pick) {
        use dialogs::{Dialog, FileKind};
        match p {
            // they take what is under the pointer, which is on the menu now: use the box
            menus::Pick::Tcl(tcl) if matches!(tcl.as_str(), "select" | "magic::select cell") => {
                let at = self.box_point();
                self.run_tcl_at(&tcl, at);
            }
            menus::Pick::Tcl(tcl) => self.run_tcl(&tcl),
            menus::Pick::Check(label, on) => match label.as_str() {
                "Toolbar" => self.palette.show = on,
                // one of them is always on
                l if theme::THEMES.iter().any(|t| t.0 == l) => {
                    if let Some((_, _, t)) = theme::THEMES.into_iter().find(|t| t.0 == l) {
                        self.set_theme(ctx, t);
                        if let Err(e) = theme::save(t) {
                            self.message = format!("the theme could not be saved: {e}");
                        }
                    }
                }
                "Toolbar Hide Locked" => self.palette.hide_locked = on,
                "Cell Manager" => {
                    self.managers.cell.show = on;
                    if on {
                        self.managers.cell.refresh(&self.magic);
                    }
                }
                "Library Manager" => {
                    self.managers.lib.show = on;
                    if on {
                        self.managers.lib.refresh(&self.magic);
                    }
                }
                "Tech Manager" => {
                    self.managers.tech.show = on;
                    if on {
                        self.managers.tech.refresh(&self.magic);
                    }
                }
                "DRC Manager" => {
                    self.managers.drc.show = on;
                    if on {
                        // (the status line starts the reading: follow)
                        self.managers.drc.forget();
                        self.status_dirty = true;
                    }
                }
                "3D Display" => {
                    if on {
                        self.view3d.open(&self.magic);
                    } else {
                        self.view3d.open = false;
                    }
                }
                "Window Command Entry" => {
                    self.console.show = on;
                    if on {
                        self.console.focus();
                    }
                }
                _ => {
                    if let Some(tcl) = menus::check_tcl(&label, on) {
                        self.run_tcl(&tcl);
                    }
                }
            },
            menus::Pick::Action(a) => match a.as_str() {
                "open:mag" => self.dialog = Some(Dialog::file(FileKind::OpenMag)),
                "open:gds" => {
                    self.gds_read.show(&self.magic);
                    focus_window(ctx, "gds-read");
                }
                "open:getcell" => self.dialog = Some(Dialog::file(FileKind::GetCell)),
                "save:mag" => self.dialog = Some(Dialog::file(FileKind::SaveMag)),
                "save:gds" => {
                    self.point_at_active();
                    self.gds_write.show(&self.magic);
                    focus_window(ctx, "gds-write");
                }
                "grid" => {
                    // the present size, of the window the menu is for
                    self.run_tcl("lindex [grid what] 2");
                    let get = |c: &str| {
                        self.magic
                            .ask(c)
                            .ok()
                            .filter(|r| r.ok())
                            .and_then(|r| r.result.trim().parse::<f64>().ok())
                    };
                    let units = get("expr {[lindex [grid what] 2] - [lindex [grid what] 0]}");
                    let step = get("cif scale output");
                    let lambda =
                        get("expr {double([lindex [tech lambda] 1]) / [lindex [tech lambda] 0]}");
                    self.message.clear();
                    self.dialog = Some(Dialog::Grid(dialogs::GridDialog::new(
                        units.unwrap_or(1.0),
                        step.unwrap_or(1.0),
                        lambda.unwrap_or(1.0),
                    )));
                }
                "prompt:new" => {
                    self.dialog = Some(Dialog::Prompt {
                        title: "New cell".into(),
                        template: "load %s".into(),
                        text: String::new(),
                        focus: true,
                    })
                }
                "prompt:saveas" => {
                    self.dialog = Some(Dialog::Prompt {
                        title: "Save cell as".into(),
                        template: "save %s".into(),
                        text: String::new(),
                        focus: true,
                    })
                }
                "quit:saveall" => {
                    self.run_tcl("writeall force");
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
                "quit" => {
                    let modified = self
                        .magic
                        .ask("cellname list modified")
                        .map(|r| r.result.trim().to_string())
                        .unwrap_or_default();
                    if modified.is_empty() {
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Close,
                        );
                    } else {
                        self.dialog = Some(Dialog::ConfirmQuit { modified });
                    }
                }
                "about" => self.about = true,
                "window:maze" => self.run_tcl("genmazehelper"),
                "window:techbuilder" => self.run_tcl("::rmg::techbuilder"),
                "window:mcp" => self.mcp_window = true,
                "window:keybind" => self.keybind.open(&self.magic, &self.menus),
                "window:boxstyle" => {
                    self.box_window.open = true;
                    focus_window(ctx, "boxstyle");
                }
                "window:drcmgr" => {
                    let label = "DRC Manager".to_string();
                    self.checks.insert(label.clone(), true);
                    self.menu_pick(ctx, menus::Pick::Check(label, true));
                    focus_window(ctx, "drcmgr");
                }
                "export:window" => {
                    self.export.show();
                    focus_window(ctx, "export");
                }
                "window:console" => {
                    self.console.focus();
                    self.checks.insert("Window Command Entry".into(), true);
                }
                "window:texthelper" => {
                    self.managers.text.show = true;
                    self.managers.text.refresh(&self.magic);
                }
                "window:reorderlayers" => {
                    let names = self.palette.names();
                    let wid = self.active;
                    self.managers.layers.open(&self.magic, names, wid);
                }
                // Window ▸ New / Clone / Close (wrapper.tcl openwrapper / closewrapper)
                "window:new" => self.run_tcl("openwindow"),
                "window:clone" => self.run_tcl("openwindow [cellname list window]"),
                "window:close" => {
                    if self.layout_count() <= 1 {
                        // the last layout window: as closing Magic's last wrapper, quit
                        self.menu_pick(ctx, menus::Pick::Action("quit".into()));
                    } else {
                        let wid = self.active;
                        self.run_tcl(&format!("closewindow {wid}"));
                    }
                }
                "window:quickstart" => self.quickstart = true,
                "window:findcommand" => self.finder.show(&self.magic, &self.kb_list, &self.menus),
                "web:magic" => self.open_external(help::WEBSITE),
                other => {
                    if let Some(f) = other.strip_prefix("doc:") {
                        self.open_doc(f);
                    } else if let Some(c) = other.strip_prefix("cell:") {
                        self.practice(c);
                    } else {
                        self.message = format!("{other}: not available yet");
                    }
                }
            },
        }
    }

    /// The console in its own native window (as Magic's tkcon).
    fn console_window(&mut self, ctx: &egui::Context) {
        if !self.console.show {
            // keep the log current while hidden
            if self.console.collect(&self.magic) {
                self.pace.busy();
            }
            return;
        }
        let id = egui::ViewportId::from_hash_of("rmg-console");
        if std::mem::take(&mut self.console.raise) {
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
        }
        let builder = egui::ViewportBuilder::default()
            .with_icon(icon::data())
            .with_title("rMagic console")
            .with_inner_size([760.0, 320.0]);
        let (out, closed) = ctx.show_viewport_immediate(id, builder, |ui, _class| {
            let mut out = console::Outcome::default();
            egui::CentralPanel::default().show(ui, |ui| {
                out = self.console.ui(ui, &self.magic);
            });

            (out, ui.input(|i| i.viewport().close_requested()))
        });
        if closed {
            self.console.show = false;
            self.checks.insert("Window Command Entry".into(), false);
        }
        if out.save {
            self.console.save();
        }
        if out.leave {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        if let Some(cmd) = out.ran {
            self.main.title.clear();
            self.status_dirty = true;
            self.managers.after_command(&self.magic, &cmd);
            if cmd.contains("tech") {
                self.palette.build(&self.magic, ctx);
            }
        }
    }

    /// Options ▸ Box Style (boxstyle.rs), in its own window.
    fn boxstyle_window(&mut self, ctx: &egui::Context) {
        let (w, style) = (&mut self.box_window, &mut self.box_style);
        if w.open {
            let mut close = false;
            let closed = show_window(
                ctx,
                "boxstyle",
                "Box Style",
                Fit::Content,
                &mut self.fitted,
                |ui| close = w.ui(ui, style),
            );
            w.open = !(closed || close);
        }
        let dragging = w.open && ctx.input(|i| i.pointer.any_down());
        if let Some(e) = w.save(style, dragging) {
            self.message = e;
        }
    }

    /// File ▸ Export Window (export.rs), in its own window.
    fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export.open {
            return;
        }
        let wid = self.active;
        let layout = self
            .frames
            .lock()
            .is_ok_and(|f| f.get(&wid).is_some_and(|f| f.client == "layout"));
        let (w, magic, outline) = (&mut self.export, self.magic.handle(), self.box_style.color);
        let mut press = None;
        let closed = show_window(
            ctx,
            "export",
            "Export window",
            Fit::Content,
            &mut self.fitted,
            |ui| press = w.ui(ui, &magic, (wid, layout), outline),
        );
        if closed || press == Some(export::Press::Close) {
            self.export.open = false;
        }
        if press == Some(export::Press::Export) {
            let cell = self.magic.ask("cellname list window");
            let cell = cell.map(|r| r.result).unwrap_or_default();
            let mut d = filedialog::FileDialog::new(
                dialogs::FileKind::Export,
                std::env::current_dir().unwrap_or_default(),
            );
            d.name = self.export.file_name(cell.trim());
            self.dialog = Some(dialogs::Dialog::File(d));
        }
    }

    /// Options ▸ Key Bindings (keybind.rs), in its own window.
    fn keybind_window(&mut self, ctx: &egui::Context) {
        if !self.keybind.open {
            return;
        }
        let (kb, magic) = (&mut self.keybind, &self.magic);
        let mut run = None;
        if show_window(
            ctx,
            "keybind",
            "Key Bindings",
            Fit::Fill([720.0, 640.0]),
            &mut self.fitted,
            |ui| run = kb.ui(ui, magic),
        ) {
            self.keybind.open = false;
        }
        match run {
            Some(keybind::Run::Menu(p)) => self.menu_path(ctx, &p),
            Some(keybind::Run::Tcl(c)) => self.run_tcl(&c),
            Some(keybind::Run::Load) => {
                self.dialog = Some(dialogs::Dialog::file(dialogs::FileKind::LoadKeys))
            }
            Some(keybind::Run::Save) => {
                self.dialog = Some(dialogs::Dialog::file(dialogs::FileKind::SaveKeys))
            }
            None => {}
        }
    }

    /// A script asked for a file (tkreplace.tcl tk_getOpenFile / tk_getSaveFile: `req` is
    /// "open" or "save", or empty): show the file dialog, which answers the script.
    fn file_request(&mut self, req: &str) {
        if req.is_empty() || self.dialog.is_some() {
            return;
        }
        let kind = if req == "save" {
            dialogs::FileKind::TkSave
        } else {
            dialogs::FileKind::TkOpen
        };
        self.dialog = Some(dialogs::Dialog::file(kind));
    }

    /// Show the question Magic asked, in place of an earlier one.
    fn question(&mut self) {
        use dialogs::Dialog;
        if !matches!(self.dialog, None | Some(Dialog::Question { .. })) {
            return;
        }
        let q = self
            .magic
            .ask("string cat [expr {$::rmg::question ne {}}] [::rmg::take_question]")
            .map(|r| r.result)
            .unwrap_or_default();
        if let Some(d) = Dialog::question(q.get(1..).unwrap_or_default()) {
            self.dialog = Some(d);
        } else if q.starts_with('0') && self.dialog.is_some() {
            self.dialog = None; // answered in the console, or by an MCP client
        }
    }

    /// Menus added by scripts and PDKs (bsitools.tcl / toolkit.tcl `add_menu*`,
    /// `add_toolkit_*`, a PDK's additions to Magic's menus): in the macOS menu bar too.
    fn user_menus(&mut self, ctx: &egui::Context) {
        // one query per frame: the menus' generation, and a script's file-dialog request
        let r = self
            .magic
            .ask(
                "string cat [if {[info exists ::rmg::um(gen)]} {set ::rmg::um(gen)}] \\t \
                 [if {[info commands ::rmg::take_filereq] ne {}} {lindex [::rmg::take_filereq] 0}]",
            )
            .map(|r| r.result)
            .unwrap_or_default();
        let (gen, req) = r.split_once('\t').unwrap_or((r.as_str(), ""));
        let (gen, req) = (gen.to_string(), req.trim().to_string());
        self.file_request(&req);
        self.question();
        self.menu_requests(ctx); // from a script
        if gen == self.user_menu_gen {
            return;
        }
        self.user_menu_gen = gen;
        let state = self
            .magic
            .ask("::rmg::um_state")
            .map(|r| r.result)
            .unwrap_or_default();
        self.menus = menus::merge_user_menus(&self.base_menus, &state);
        self.kb_list.clear(); // the new items' keys
        self.update_menu_keys(ctx);
        #[cfg(target_os = "macos")]
        if self.native.is_some() {
            self.native = None;
            self.init_native_menu(ctx);
        }
        let _ = ctx;
    }

    /// The toolkit's device parameter dialog (`magic::gencell`, Ctrl+P, PDK device menus)
    /// in its own window.
    fn gencell_window(&mut self, ctx: &egui::Context) {
        self.gencell.poll(&self.magic);
        if !self.gencell.open {
            return;
        }
        let mut cmds = Vec::new();
        let g = &mut self.gencell;
        if show_window(
            ctx,
            "params",
            "Device parameters",
            Fit::Content,
            &mut self.fitted,
            |ui| {
                cmds = g.ui(ui);
            },
        ) {
            cmds.push("::rmg::gc_button close".into());
        }
        for c in cmds {
            self.run_tcl(&c);
        }
    }

    /// The settings window of a layout tool, opened from the Tools menu.
    fn form_window(&mut self, ctx: &egui::Context) {
        self.form.pick_path();
        self.form.poll(&self.magic);
        if !self.form.open() {
            return;
        }
        let mut cmds = Vec::new();
        let (id, title) = (self.form.id(), self.form.title().to_string());
        let f = &mut self.form;
        if show_window(ctx, &id, &title, Fit::Content, &mut self.fitted, |ui| {
            cmds = f.ui(ui);
        }) {
            cmds.push("layout::form_close".into());
        }
        for c in cmds {
            self.run_tcl(&c);
        }
    }

    /// The maze router helper and its parameters, and the technology builder (P6-3).
    fn tool_windows(&mut self, ctx: &egui::Context) {
        self.maze.poll(&self.magic);
        let mut cmds = Vec::new();
        if self.maze.open {
            let m = &mut self.maze;
            let mut out = toolwins::MazeOut::default();
            if show_window(
                ctx,
                "mazehelper",
                "Maze Router",
                Fit::Content,
                &mut self.fitted,
                |ui| {
                    out = m.ui(ui);
                },
            ) {
                cmds.push("destroy .mazehelper".to_string());
            }
            cmds.extend(out.cmds);
            if out.load {
                self.dialog = Some(dialogs::Dialog::file(dialogs::FileKind::Netlist));
            }
        }
        if self.maze.params {
            let m = &self.maze;
            if show_window(
                ctx,
                "mazeparams",
                "Maze Router Parameters",
                Fit::Content,
                &mut self.fitted,
                |ui| {
                    m.params_ui(ui);
                },
            ) {
                cmds.push("destroy .mazeparams".to_string());
            }
        }
        if self.maze.techbuilder && !self.techbuilder.open {
            self.techbuilder.open(&self.magic);
        }
        if self.techbuilder.open {
            let t = &mut self.techbuilder;
            let mut tc = Vec::new();
            if show_window(
                ctx,
                "techbuilder",
                "Technology Builder",
                Fit::Content,
                &mut self.fitted,
                |ui| {
                    tc = t.ui(ui);
                },
            ) {
                t.open = false;
                tc.push("destroy .techbuilder".into());
            }
            cmds.extend(tc);
        }
        for c in cmds {
            self.run_tcl(&c);
        }
    }

    /// Options ▸ 3D Display: the native 3D view in its own window.
    fn view3d_window(&mut self, ctx: &egui::Context) {
        if !self.view3d.open {
            return;
        }
        let v = &mut self.view3d;
        let mut reload = false;
        if show_window(
            ctx,
            "view3d",
            "3D View",
            Fit::Fill([980.0, 660.0]),
            &mut self.fitted,
            |ui| {
                reload = v.ui(ui);
            },
        ) {
            self.view3d.open = false;
            self.checks.insert("3D Display".into(), false);
        }
        if reload {
            self.view3d.load(&self.magic);
        }
    }

    /// File ▸ MCP Server: start / stop the local MCP server (127.0.0.1 + token) and show
    /// how an MCP client connects to it.
    fn mcp_window(&mut self, ctx: &egui::Context) {
        if !self.mcp_window {
            return;
        }
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "rmagic".into());
        let (mut start, mut stop) = (false, false);
        let (srv, err) = (&self.mcp, &self.mcp_error);
        let closed = show_window(
            ctx,
            "mcp",
            "MCP Server",
            Fit::Content,
            &mut self.fitted,
            |ui| {
                ui.set_max_width(560.0);
                match srv {
                    Some(s) => {
                        ui.horizontal(|ui| {
                            ui.colored_label(egui::Color32::from_rgb(0, 140, 0), "Running");
                            ui.label(format!("on 127.0.0.1:{}", s.port));
                            if ui.button("Stop").clicked() {
                                stop = true;
                            }
                        });
                        ui.label(format!(
                            "Connection file (port and token, readable by you only):\n{}",
                            s.info.display()
                        ));
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.label("Stopped");
                            if ui.button("Start").clicked() {
                                start = true;
                            }
                        });
                    }
                }
                if !err.is_empty() {
                    ui.colored_label(egui::Color32::from_rgb(200, 30, 30), err.as_str());
                }
                ui.separator();
                ui.label("Lets an MCP client (e.g. Claude Code) on this computer run Tcl in this rMagic and see its windows. Clients must present the token from the connection file; anyone who can read that file can run commands as you.");
                ui.add_space(4.0);
                ui.label("Connect Claude Code to this window (its server also starts with `rmagic --mcp-serve`):");
                let attach = format!("claude mcp add rmagic-window -- {exe} mcp --attach");
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&attach).monospace()).wrap());
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(attach.clone());
                    }
                });
                ui.label("Or a separate off-screen rMagic, without this window:");
                let own = format!("claude mcp add rmagic -- {exe} mcp");
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&own).monospace()).wrap());
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(own.clone());
                    }
                });
            },
        );
        if closed {
            self.mcp_window = false;
        }
        if stop {
            self.mcp = None; // stops the server and deletes the connection file
        }
        if start {
            self.start_mcp(0);
        }
    }

    /// Start the MCP server on `port` of 127.0.0.1 (0: the system chooses).
    fn start_mcp(&mut self, port: u16) {
        let dir = rmg_mcp::tcp::info_dir();
        match rmg_mcp::tcp::TcpServer::start(self.magic.handle(), &dir, port) {
            Ok(s) => {
                self.mcp = Some(s);
                self.mcp_error.clear();
            }
            Err(e) => self.mcp_error = format!("could not start: {e}"),
        }
    }

    /// `--mcp-serve`: start the server with the window, and say so in the console; the
    /// MCP window opens only if that failed.
    fn serve_mcp(&mut self, port: u16) {
        self.start_mcp(port);
        match &self.mcp {
            Some(s) => self.console.push(
                console::Kind::Out,
                &format!("MCP server running on 127.0.0.1:{}\n", s.port),
            ),
            None => {
                self.console.push(
                    console::Kind::Err,
                    &format!("MCP server: {}\n", self.mcp_error),
                );
                self.mcp_window = true;
            }
        }
    }

    /// Load a technology: the layers in the list change with it.
    fn change_tech(&mut self, ctx: &egui::Context, cmd: &str) {
        self.run_tcl(cmd);
        self.palette.order = None;
        self.palette.build(&self.magic, ctx);
    }

    fn open_external(&mut self, target: &str) {
        self.message = match help::open_external(target) {
            Ok(()) => format!("opening {target}"),
            Err(e) => format!("error: {e}"),
        };
    }

    /// Open a help file (`runtime/magic/docs`) with the system's program.
    fn open_doc(&mut self, rel: &str) {
        match help::doc(rel) {
            Ok(f) => self.open_external(&f.to_string_lossy()),
            Err(e) => self.message = format!("error: {e}"),
        }
    }

    /// Open the user's copy of a tutorial's practice cell.
    fn practice(&mut self, name: &str) {
        let tech = self
            .magic
            .ask("tech name")
            .map(|r| r.result.trim().to_string())
            .unwrap_or_default();
        if !tech.starts_with("scmos") {
            self.message = format!(
                "error: the practice cells need the technology scmos, not {tech}: start rmagic -T scmos"
            );
            return;
        }
        match help::practice_dir() {
            Ok(d) => {
                self.run_tcl(&help::practice_tcl(&d, name));
                if !self.message.starts_with("error") {
                    let _ = self.magic.eval("view");
                    self.message = format!("{name}: your own copy");
                }
            }
            Err(e) => self.message = format!("error: {e}"),
        }
    }

    /// Help ▸ Find Command and Quick Start.
    fn help_windows(&mut self, ctx: &egui::Context) {
        if self.finder.open {
            let f = &mut self.finder;
            let mut ask = None;
            if show_window(
                ctx,
                "findcommand",
                "Find Command",
                Fit::Fill([860.0, 560.0]),
                &mut self.fitted,
                |ui| ask = f.ui(ui),
            ) {
                self.finder.open = false;
            }
            match ask {
                Some(help::Ask::Console(c)) => {
                    self.console.prefill(&c);
                    self.checks.insert("Window Command Entry".into(), true);
                }
                Some(help::Ask::Doc(d)) => self.open_doc(&d),
                Some(help::Ask::Menu(p)) => self.menu_path(ctx, &p),
                None => {}
            }
        }
        if self.quickstart {
            let list = keybind::parse_list(&self.kb_list, "");
            let key = |cmd: &str| {
                list.iter()
                    .find(|b| b.cmd.split_whitespace().eq(cmd.split_whitespace()))
                    .map(|b| keybind::pretty(&b.key))
                    .unwrap_or_default()
            };
            let mut act = None;
            if show_window(
                ctx,
                "quickstart",
                "Quick Start",
                Fit::Content,
                &mut self.fitted,
                |ui| act = help::quick_start(ui, &key),
            ) {
                self.quickstart = false;
            }
            match act {
                Some(help::Start::Practice) => self.practice("tut2a"),
                Some(help::Start::Tutorial) => self.open_doc("tutorials/tut1.pdf"),
                Some(help::Start::Find) => {
                    self.finder.show(&self.magic, &self.kb_list, &self.menus)
                }
                Some(help::Start::Close) => self.quickstart = false,
                None => {}
            }
        }
    }

    /// About rMagic: the icon, versions and licences.
    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let tex = self
            .about_tex
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "rmagic-icon",
                    egui::ColorImage::from_rgba_unmultiplied([256, 256], &icon::rgba(256)),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone();
        let tcl = self
            .magic
            .ask("info patchlevel")
            .map(|r| r.result)
            .unwrap_or_default();
        let mut close = false;
        if show_window(
            ctx,
            "about",
            "About rMagic",
            Fit::Content,
            &mut self.fitted,
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new((tex.id(), egui::vec2(128.0, 128.0))));
                    ui.heading("rMagic");
                    ui.label(format!("version {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(6.0);
                    ui.label("Magic VLSI 8.3.717 layout editor");
                    ui.label(format!("C core and Tcl {tcl} · native front end in Rust"));
                    ui.label("no X11, Tk or XQuartz");
                    ui.add_space(6.0);
                    ui.small("rMagic: MIT licence");
                    ui.small("Magic VLSI: © 1985, 1990 Regents of the University of California");
                    ui.small("and its contributors; permissive licence (vendor/magic/LICENSE)");
                    ui.add_space(6.0);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
            },
        ) {
            close = true;
        }
        if close {
            self.about = false;
        }
    }

    /// The manager windows (each a native window, as Magic's Tk toplevels).
    fn manager_windows(&mut self, ctx: &egui::Context) {
        let mut cmds: Vec<String> = Vec::new();
        let m = &self.magic;
        let active = self.active;
        let mg = &mut self.managers;
        let fitted = &mut self.fitted;
        let mut closed = Vec::new();
        if mg.cell.show
            && show_window(
                ctx,
                "cellmgr",
                "Cell Manager",
                Fit::Fill([420.0, 480.0]),
                fitted,
                |ui| {
                    cmds.extend(mg.cell.ui(ui, m));
                },
            )
        {
            closed.push("Cell Manager");
            mg.cell.show = false;
        }
        if mg.drc.show && self.drc.0 != "busy" && mg.drc.read_on(m) {
            self.pace.busy();
        }
        if mg.drc.show
            && show_window(
                ctx,
                "drcmgr",
                "DRC Manager",
                Fit::Fill([560.0, 420.0]),
                fitted,
                |ui| {
                    cmds.extend(mg.drc.ui(ui, active));
                },
            )
        {
            closed.push("DRC Manager");
            mg.drc.show = false;
        }
        if mg.lib.show
            && show_window(
                ctx,
                "libmgr",
                "Library Manager",
                Fit::Fill([460.0, 480.0]),
                fitted,
                |ui| {
                    cmds.extend(mg.lib.ui(ui, m));
                },
            )
        {
            closed.push("Library Manager");
            mg.lib.show = false;
        }
        let mut tech_cmds = Vec::new();
        if mg.tech.show
            && show_window(ctx, "techmgr", "Tech Manager", Fit::Content, fitted, |ui| {
                tech_cmds = mg.tech.ui(ui);
            })
        {
            closed.push("Tech Manager");
            mg.tech.show = false;
        }
        if mg.tech.take_open() {
            self.dialog = Some(dialogs::Dialog::file(dialogs::FileKind::OpenTech));
        }
        let mut text_close = false;
        if mg.text.show
            && show_window(
                ctx,
                "texthelper",
                "Text helper",
                Fit::Content,
                fitted,
                |ui| {
                    let (c, close) = mg.text.ui(ui, m);
                    cmds.extend(c);
                    text_close = close;
                },
            )
        {
            text_close = true;
        }
        if text_close {
            mg.text.show = false;
        }
        let mut order = None;
        let mut layer_cmds = Vec::new();
        if mg.layers.show {
            let icons = self.palette.icon_ids();
            let wid = self.active;
            if show_window(
                ctx,
                "layermgr",
                "Layer Manager",
                Fit::Fill([430.0, 560.0]),
                fitted,
                |ui| {
                    let (c, o) = mg.layers.ui(ui, m, wid, &|n: &str| icons.get(n).copied());
                    layer_cmds = c;
                    order = o;
                },
            ) {
                mg.layers.show = false;
            }
        }
        cmds.extend(layer_cmds.iter().cloned());
        for c in closed {
            self.checks.insert(c.to_string(), false);
        }
        // lock changes redraw the palette's icons (locked layers are pale)
        let rebuild = !tech_cmds.is_empty() || layer_cmds.iter().any(|c| c.starts_with("tech "));
        for c in cmds.iter().chain(tech_cmds.iter()) {
            self.run_tcl(c);
        }
        if rebuild {
            self.palette.order = None;
            self.palette.build(&self.magic, ctx);
        }
        if let Some(o) = order {
            self.palette.order = Some(o);
            self.palette.build(&self.magic, ctx);
        }
    }

    /// Screenshot mode (testing without screen-recording permission): request a
    /// screenshot at frame 90, save it as PNG, close the window.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else {
            return;
        };
        self.frame_nr += 1;
        if self.frame_nr == 30 {
            // RMG_UI_COMMANDS: lines typed into the console before the screenshot (tests)
            if let Ok(cmds) = std::env::var("RMG_UI_COMMANDS") {
                for c in cmds.lines().filter(|c| !c.trim().is_empty()) {
                    self.console.run(&self.magic, c);
                }
            }
            // RMG_UI_OPEN: windows to open (tests): cell,drc,lib,tech,3d,text,reorder
            if let Ok(list) = std::env::var("RMG_UI_OPEN") {
                for w in list.split(',') {
                    let pick = match w.trim() {
                        "cell" => menus::Pick::Check("Cell Manager".into(), true),
                        "drc" => menus::Pick::Check("DRC Manager".into(), true),
                        "lib" => menus::Pick::Check("Library Manager".into(), true),
                        "tech" => menus::Pick::Check("Tech Manager".into(), true),
                        "3d" => menus::Pick::Check("3D Display".into(), true),
                        "text" => menus::Pick::Action("window:texthelper".into()),
                        "reorder" | "layers" => menus::Pick::Action("window:reorderlayers".into()),
                        // any menu action, e.g. action:open:mag, action:window:new
                        w if w.starts_with("action:") => menus::Pick::Action(w[7..].into()),
                        _ => continue,
                    };
                    self.menu_pick(ctx, pick);
                }
            }
        }
        if self.frame_nr == 90 {
            let slot = self.shot_img.clone();
            let c2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
                c2.request_repaint();
            });
        }
        let img = self.shot_img.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = img {
            save_png(&img, &path);
            self.shot_saved = true;
            // also each Magic window's own pixels (to tell driver from upload problems)
            let stem = path.with_extension("");
            let ids: Vec<i32> = self
                .frames
                .lock()
                .map(|f| f.keys().copied().collect())
                .unwrap_or_default();
            for wid in ids {
                if let Ok(Some(png)) = self.magic.run(move || rmg_driver::window_png(wid)) {
                    let _ = std::fs::write(format!("{}_w{wid}.png", stem.display()), png);
                }
            }
        }
        if self.shot_saved || self.frame_nr > 600 {
            if !self.shot_saved {
                eprintln!("rmagic: no screenshot from the window system");
            }
            self.shot = None;
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
    }
}

impl App {
    /// App state for replay checks (`expect NAME ui:<query> == VALUE`).
    fn ui_query(&self, q: &str) -> String {
        match q.trim() {
            "console" => self.console.text(20),
            "console-shown" => self.console.show.to_string(),
            "cellmgr" => self.managers.cell.selected_def(),
            // the Magic windows shown in native windows of their own (besides the main one)
            "windows" => self.extra.iter().filter(|v| v.wid >= 0).count().to_string(),
            "status-caption" => self.main.caption.clone(),
            "status-box" => self.main.boxtext.clone(),
            "status-pos" => match &self.cursor_text {
                Some((w, _, t)) if *w == self.main.wid => t.clone(),
                _ => self.main.boxtext.clone(),
            },
            "drc" => format!("{} {}", self.drc.0, self.drc.1),
            // the DRC manager: shown, and which error of how many
            "drc-list" => format!("{} {}", self.managers.drc.show, self.managers.drc.state()),
            // the theme chosen in the menu
            "theme" => theme::THEMES
                .iter()
                .filter(|t| self.checks.get(t.0).copied().unwrap_or(false))
                .map(|t| t.1)
                .collect(),
            "box-style" => format!("{} {:?}", self.box_window.open, self.box_style),
            "drc-text" => drc_status(&self.drc.0, self.drc.1).1,
            "view3d" => format!(
                "{} {}",
                self.view3d.open,
                self.view3d.visible_layers().join(",")
            ),
            "dialog" => self
                .dialog
                .as_ref()
                .map(|d| d.title().to_string())
                .unwrap_or_default(),
            // rMagic's own windows that are open
            "open" => [
                ("mcp", self.mcp_window),
                ("export", self.export.open),
                ("gds-read", self.gds_read.open),
                ("gds-write", self.gds_write.open),
                ("cellmgr", self.managers.cell.show),
                ("libmgr", self.managers.lib.show),
                ("techmgr", self.managers.tech.show),
                ("drcmgr", self.managers.drc.show),
                ("texthelper", self.managers.text.show),
                ("layers", self.managers.layers.show),
                ("3d", self.view3d.open),
                ("boxstyle", self.box_window.open),
                ("keybind", self.keybind.open),
                ("find", self.finder.open),
                ("quickstart", self.quickstart),
                ("about", self.about),
                ("console", self.console.show),
                ("toolbar", self.palette.show),
            ]
            .iter()
            .filter(|w| w.1)
            .map(|w| w.0)
            .collect::<Vec<_>>()
            .join(" "),
            // a menu option with a check mark: "check Crosshair"
            q if q.starts_with("check ") => self
                .checks
                .get(&q[6..])
                .copied()
                .unwrap_or(false)
                .to_string(),
            // the dialog's typed name (file dialogs: the name field; prompts: the text)
            "dialog-text" => self
                .dialog
                .as_ref()
                .map(|d| d.text().to_string())
                .unwrap_or_default(),
            // the Key Bindings window: open, and its message line
            "keybind" => format!("{} {}", self.keybind.open, self.keybind.message()),
            // Help: Find Command (open, hits, selected), Quick Start, the message line
            "find" => self.finder.state(),
            "layers" => self.palette.names().join(" "),
            "techs" => self.managers.tech.tech_names().join(" "),
            "quickstart" => self.quickstart.to_string(),
            "message" => self.message.clone(),
            "keybind-key" => self.keybind.key().to_string(),
            // the keys the menus show for an option: "menu-key File > Open..."
            q if q.starts_with("menu-key ") => {
                self.menu_texts.get(&q[9..]).cloned().unwrap_or_default()
            }
            // the device dialog: its title, or "" when closed
            "gencell" => {
                if self.gencell.open {
                    self.gencell.title().to_string()
                } else {
                    String::new()
                }
            }
            // the settings window of a layout tool: its title and message
            "form" => self.form.state(),
            other => format!("unknown ui query {other:?}"),
        }
    }
}

/// RMG_UI_EVENTS=<script>: the replay to run (results in RMG_UI_EVENTS_OUT, default
/// `target/replay`).
fn replay_from_env() -> Option<replay::Runner> {
    let path = std::env::var_os("RMG_UI_EVENTS")?;
    let out = std::env::var_os("RMG_UI_EVENTS_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("target/replay"));
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!(
                "rmagic: RMG_UI_EVENTS: {}: {e}",
                std::path::Path::new(&path).display()
            );
            std::process::exit(2);
        }
    };
    match replay::parse(&text) {
        Ok(steps) => Some(replay::Runner::new(steps, out)),
        Err(e) => {
            eprintln!("rmagic: RMG_UI_EVENTS: {e}");
            std::process::exit(2);
        }
    }
}

impl App {
    /// Run the replay script: the next steps until one needs frames to pass.
    fn replay_frame(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.replay.take() else {
            return;
        };
        self.replay_steps(ctx, &mut r);
        self.replay = Some(r);
        ctx.request_repaint();
    }

    fn replay_steps(&mut self, ctx: &egui::Context, r: &mut replay::Runner) {
        use replay::Step;
        if r.done {
            return;
        }
        if let Some(name) = r.shot.clone() {
            match self.shot_img.lock().ok().and_then(|mut s| s.take()) {
                Some(img) => {
                    let _ = std::fs::create_dir_all(&r.out);
                    save_png(&img, &r.out.join(format!("{name}.png")));
                    r.log.push(format!("SHOT {name}.png"));
                    r.shot = None;
                }
                None => return,
            }
        }
        if r.wait > 0 {
            r.wait -= 1;
            return;
        }
        // RMG_UI_REPLAY_PAUSE=<frames>: extra frames after each step (to watch a replay)
        let pause: u32 = std::env::var("RMG_UI_REPLAY_PAUSE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if pause > 0 && r.next > 0 && !r.paused {
            r.paused = true;
            r.wait = pause;
            return;
        }
        r.paused = false;
        let ppp = ctx.pixels_per_point();
        while let Some(step) = r.steps.get(r.next).cloned() {
            r.next += 1;
            match step {
                Step::Wait(n) => {
                    r.wait = n;
                    return;
                }
                Step::Move(fx, fy) => {
                    let Some((_, rect, _, _)) = self.canvas else {
                        r.log.push("FAIL move: no layout canvas".into());
                        continue;
                    };
                    r.pointer = rect.min + egui::vec2(fx * rect.width(), fy * rect.height());
                    r.pending.push(egui::Event::PointerMoved(r.pointer));
                    r.wait = 3;
                    return;
                }
                Step::At(x, y) => {
                    let Some((wid, rect, pw, ph)) = self.canvas else {
                        r.log.push("FAIL at: no layout canvas".into());
                        continue;
                    };
                    // two probes: window pixel -> Magic's cursor position (layout units)
                    let probe = |px: i32, py: i32| -> Option<(f64, f64)> {
                        self.magic
                            .run(move || rmg_driver::set_point(wid, px, py))
                            .ok()?;
                        let c = self.magic.ask("cursor").ok()?.result;
                        let mut it = c.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
                        Some((it.next()?, it.next()?))
                    };
                    let (p0, p1) = ((pw / 4, ph / 4), (3 * pw / 4, 3 * ph / 4));
                    let (l0, l1) = (probe(p0.0, p0.1), probe(p1.0, p1.1));
                    let hit = l0
                        .zip(l1)
                        .and_then(|(l0, l1)| replay::layout_to_pixel(p0, l0, p1, l1, x, y));
                    if std::env::var_os("RMG_UI_DEBUG_REPLAY").is_some() {
                        r.log.push(format!(
                            "NOTE at {x} {y}: probes {p0:?}->{l0:?} {p1:?}->{l1:?} => {hit:?} (canvas {pw}x{ph})"
                        ));
                    }
                    let Some((px, py)) = hit else {
                        r.log
                            .push(format!("FAIL at {x} {y}: no mapping from Magic's cursor"));
                        continue;
                    };
                    // the probes moved Magic's point: put it on the target, where the
                    // pointer goes (a script's Tcl, e.g. `cursor`, sees the pointer there)
                    let (tx, ty) = (px.round() as i32, py.round() as i32);
                    let _ = self.magic.run(move || rmg_driver::set_point(wid, tx, ty));
                    // window pixels (y up) -> points (y down)
                    r.pointer = egui::pos2(
                        rect.min.x + px as f32 / ppp,
                        rect.min.y + (ph as f32 - py as f32) / ppp,
                    );
                    if !rect.contains(r.pointer) {
                        r.log.push(format!("FAIL at {x} {y}: outside the window"));
                    }
                    r.pending.push(egui::Event::PointerMoved(r.pointer));
                    r.wait = 3;
                    return;
                }
                Step::Click(p) => {
                    r.pending.extend(replay::click_events(r.pointer, p));
                    r.wait = 4;
                    return;
                }
                Step::Key(k, m) => {
                    r.pending.extend(replay::key_events(k, m));
                    r.wait = 4;
                    return;
                }
                Step::Wheel(dx, dy, m) => {
                    r.pending.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(dx, dy),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: m,
                    });
                    r.wait = 4;
                    return;
                }
                Step::Text(t) => {
                    r.pending.push(egui::Event::Text(t));
                    r.wait = 4;
                    return;
                }
                Step::Tcl(t) => {
                    self.status_dirty = true;
                    let wid = self.canvas.map(|c| c.0).unwrap_or(0);
                    match self.magic.eval(&t.replace("%W", &wid.to_string())) {
                        Ok(rep) if rep.ok() => {}
                        Ok(rep) => r.log.push(format!("NOTE tcl {t:?}: {}", rep.result)),
                        Err(e) => r.log.push(format!("NOTE tcl {t:?}: {e}")),
                    }
                    self.motion_wins = tkshim::motion_windows(&self.magic);
                }
                Step::Expect(name, script, want, contains) => {
                    let wid = self.canvas.map(|c| c.0).unwrap_or(0);
                    if let Some(q) = script.strip_prefix("ui:") {
                        let got = self.ui_query(q);
                        r.check(&name, &got, &want, contains);
                        continue;
                    }
                    let got = match self.magic.ask(&script.replace("%W", &wid.to_string())) {
                        Ok(rep) if rep.ok() => rep.result.trim().to_string(),
                        Ok(rep) => format!("error: {}", rep.result),
                        Err(e) => format!("error: {e}"),
                    };
                    r.check(&name, &got, &want, contains);
                }
                Step::Menu(m) => {
                    let pick = if let Some(a) = m.strip_prefix("action:") {
                        menus::Pick::Action(a.into())
                    } else if let Some(c) = m.strip_prefix("check:") {
                        let on = !self.checks.get(c).copied().unwrap_or(false);
                        menus::Pick::Check(c.into(), on)
                    } else if let Some(item) = m.strip_prefix("item:") {
                        // a menu item by "Title/Label" (scripts' and PDKs' items too)
                        let found =
                            menus::find(&self.menus, &self.checks, &item.replacen('/', " > ", 1));
                        match found {
                            Some(p) => p,
                            None => {
                                r.log.push(format!("FAIL menu {m:?}: no such item"));
                                continue;
                            }
                        }
                    } else {
                        r.log.push(format!(
                            "FAIL menu {m:?}: action:NAME, check:LABEL or item:TITLE/LABEL"
                        ));
                        continue;
                    };
                    if let Some((wid, ..)) = self.canvas {
                        self.active = wid;
                    }
                    self.menu_pick(ctx, pick);
                    r.wait = 5;
                    return;
                }
                Step::Ui(what) => {
                    let (act, arg) = what.split_once(' ').unwrap_or((what.as_str(), ""));
                    match act {
                        "keybind-capture" => self.keybind.start_capture(),
                        "box-style" => self.box_window.choose(&mut self.box_style, arg),
                        "export" => self.export.choose(arg),
                        "form" => {
                            if let Some(cmd) = self.form.choose(arg) {
                                self.run_tcl(&cmd);
                            }
                        }
                        // write the file, as Save in the file window does
                        "export-to" => {
                            let (m, wid) = (self.magic.handle(), self.active);
                            let color = self.box_style.color;
                            let path = std::path::Path::new(arg.trim());
                            self.message = self.export.save(&m, wid, color, path);
                            r.log.push(self.message.clone());
                        }
                        "gds-write" | "gds-read" => {
                            let write = act == "gds-write";
                            if arg.trim() == "show-log" {
                                self.show_gds_log(ctx, write);
                            } else if arg.trim() == "close" {
                                if write {
                                    self.gds_write.open = false;
                                } else {
                                    self.gds_read.open = false;
                                }
                            } else if arg.trim() == "go" {
                                self.gds_go(write);
                                r.log.push(self.message.clone());
                            } else if write {
                                self.gds_write.choose(&self.magic, arg.trim());
                            } else {
                                self.gds_read.choose(arg.trim());
                            }
                        }
                        "drc-next" | "drc-previous" => {
                            if let Some(c) = self.managers.drc.step(act == "drc-next") {
                                self.run_tcl(&c);
                            }
                        }
                        "drc-explain" => self.managers.drc.explain_current(),
                        "drc-ignore" => self.managers.drc.ignore_current(),
                        "find" => self.finder.set_query(arg.trim()),
                        "tech-open" => {
                            self.dialog = Some(dialogs::Dialog::file(dialogs::FileKind::OpenTech));
                        }
                        // choose a technology in the Tech Manager (and confirm it)
                        "tech" | "tech-yes" => {
                            let t = &mut self.managers.tech;
                            let mut cmd = t.choose(arg.trim());
                            if act == "tech-yes" {
                                cmd = cmd.or_else(|| t.confirm(true));
                            }
                            if let Some(c) = cmd {
                                self.change_tech(ctx, &c);
                            }
                        }
                        "keybind-set" => self.keybind.replay_set(&self.magic, arg.trim()),
                        other => r.log.push(format!("FAIL ui {other:?}: unknown")),
                    }
                    r.wait = 5;
                    return;
                }
                Step::Close(what) => {
                    // as the window's close button: the window system's close request
                    let last = self.extra.last().map(|v| v.wid.to_string());
                    let what = if what == "last" {
                        last.unwrap_or_default()
                    } else {
                        what
                    };
                    let id = match what.parse::<i32>() {
                        Ok(wid) => egui::ViewportId::from_hash_of(("magic-window", wid)),
                        Err(_) if what == "console" => {
                            egui::ViewportId::from_hash_of("rmg-console")
                        }
                        Err(_) => egui::ViewportId::from_hash_of(what.as_str()),
                    };
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Close);
                    r.wait = 10;
                    return;
                }
                Step::Embed(on) => {
                    // RMG_UI_NOEMBED=1: keep real windows (to watch a replay)
                    if std::env::var_os("RMG_UI_NOEMBED").is_none() {
                        ctx.set_embed_viewports(on);
                    }
                    r.wait = 5;
                    return;
                }
                Step::ShotMagic(w, name) => {
                    let wid = if w == "last" {
                        self.extra.last().map(|v| v.wid)
                    } else {
                        w.parse().ok()
                    };
                    let png = wid.and_then(|wid| {
                        self.magic
                            .run(move || rmg_driver::window_png(wid))
                            .ok()
                            .flatten()
                    });
                    match png {
                        Some(p) => {
                            let _ = std::fs::create_dir_all(&r.out);
                            let _ = std::fs::write(r.out.join(format!("{name}.png")), p);
                            r.log
                                .push(format!("SHOT {name}.png (Magic window {wid:?})"));
                        }
                        None => r.log.push(format!("FAIL shot-magic {w}: no pixels")),
                    }
                }
                Step::Shot(name) => {
                    let slot = self.shot_img.clone();
                    let c2 = ctx.clone();
                    ctx.request_screenshot(move |img| {
                        if let Ok(mut s) = slot.lock() {
                            *s = Some(img);
                        }
                        c2.request_repaint();
                    });
                    r.shot = Some(name);
                    return;
                }
                Step::Quit => break,
            }
        }
        let summary = r.finish();
        eprintln!(
            "rmagic: replay: {summary} ({})",
            r.out.join("replay.log").display()
        );
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }
}

/// How often the window looks for changes that come from Magic (scripts, MCP, background
/// DRC): 60 times a second while anything happens, 10 times after a second of rest.
struct Pace {
    /// when the last frame was drawn and how long after it the next was asked for
    last: std::time::Instant,
    delay: std::time::Duration,
    /// the last sign of life
    busy: std::time::Instant,
    /// the last look at titles and menus
    look: Option<std::time::Instant>,
}

impl Default for Pace {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Pace {
            last: now,
            delay: Self::FAST,
            busy: now,
            look: None,
        }
    }
}

impl Pace {
    const FAST: std::time::Duration = std::time::Duration::from_millis(16);
    const SLOW: std::time::Duration = std::time::Duration::from_millis(100);

    fn busy(&mut self) {
        self.busy = std::time::Instant::now();
    }

    /// A frame starts: true twice a second, to look at titles and menus. A frame before
    /// its time was asked for by input in one of the windows.
    fn start(&mut self) -> bool {
        let now = std::time::Instant::now();
        if now - self.last + std::time::Duration::from_millis(4) < self.delay {
            self.busy = now;
        }
        self.last = now;
        let look = self
            .look
            .is_none_or(|t| now - t >= std::time::Duration::from_millis(480));
        if look {
            self.look = Some(now);
        }
        look
    }

    /// How long to wait for the next frame.
    fn next(&mut self) -> std::time::Duration {
        let rest = self.busy.elapsed() >= std::time::Duration::from_secs(1);
        self.delay = if rest { Self::SLOW } else { Self::FAST };
        self.delay
    }
}

/// Tool windows being fitted to their contents: frames done per window id, and the
/// windows shown this frame (a window not shown is fitted again when it reopens).
#[derive(Default)]
struct Fitting {
    frames: HashMap<String, u8>,
    seen: std::collections::HashSet<String>,
}

impl Fitting {
    /// End of a UI frame: forget windows that were not shown.
    fn end_frame(&mut self) {
        let seen = std::mem::take(&mut self.seen);
        self.frames.retain(|k, _| seen.contains(k));
    }
}

/// Narrowest layer panel: one grid column.
const GRID_MIN_W: f32 = 56.0;

/// How a tool window is sized.
#[derive(Clone, Copy)]
enum Fit {
    /// a form: sized to its contents
    Content,
    /// a list that fills the window: starts at this size, grows if a row needs more
    Fill([f32; 2]),
}

/// The status bar's DRC light (none: off), its text and its tooltip.
fn drc_status(state: &str, count: u32) -> (Option<egui::Color32>, String, &'static str) {
    let errors = match count {
        1 => "1 error".to_string(),
        n => format!("{n} errors"),
    };
    let (green, yellow, red) = (
        egui::Color32::from_rgb(30, 160, 60),
        egui::Color32::from_rgb(200, 150, 0),
        egui::Color32::from_rgb(210, 40, 40),
    );
    match (state, count) {
        ("off", _) => (
            None,
            "DRC off".into(),
            "New errors are not marked. Drc menu: DRC update checks once, Auto DRC turns checking on",
        ),
        ("busy", 0) => (Some(yellow), "DRC checking".into(), "The check is running"),
        ("busy", _) => (
            Some(yellow),
            format!("DRC checking, {errors}"),
            "The check is running; these are the errors so far",
        ),
        (_, 0) => (
            Some(green),
            "DRC on".into(),
            "Checked: no design rule errors",
        ),
        _ => (
            Some(red),
            format!("DRC {errors}"),
            "Design rule errors in the layout: click to list them",
        ),
    }
}

/// Choose a file in the system's file window, starting at `path`. Not to be called while
/// drawing.
fn pick_file(kind: dialogs::FileKind, path: &std::path::Path) -> Option<std::path::PathBuf> {
    let here = std::env::current_dir().unwrap_or_default();
    let folder = path.parent().filter(|d| d.is_dir()).unwrap_or(&here);
    let mut d = filedialog::FileDialog::new(kind, folder.to_path_buf());
    d.name = (path.file_name().unwrap_or_default())
        .to_string_lossy()
        .into_owned();
    d.pick()
}

/// Bring the window that [`show_window`] shows as `id` to the front.
fn focus_window(ctx: &egui::Context, id: &str) {
    ctx.send_viewport_cmd_to(
        egui::ViewportId::from_hash_of(id),
        egui::ViewportCommand::Focus,
    );
}

/// Show a native window (an egui viewport) with `add` as its contents; true when the
/// user closed it. For the first frames after opening, the window is sized to what its
/// contents need (`fitted` counts those frames per window), with that as its minimum
/// size, so no button or field is cut off.
fn show_window(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    fit: Fit,
    fitted: &mut Fitting,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    fitted.seen.insert(id.to_string());
    let start = match fit {
        Fit::Content => [720.0, 640.0], // roomy first frame; shrunk to the contents
        Fit::Fill(s) => s,
    };
    let builder = egui::ViewportBuilder::default()
        .with_icon(icon::data())
        .with_title(title)
        .with_inner_size(start);
    let mut add = Some(add);
    let frames = fitted.frames.entry(id.to_string()).or_insert(0);
    let closed =
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(id), builder, |ui, _| {
            let mut used = egui::Vec2::ZERO;
            let margin = egui::Frame::central_panel(ui.style()).total_margin().sum();
            let measuring = *frames < 2;
            let mut grow = None;
            egui::CentralPanel::default().show(ui, |ui| {
                if let Some(f) = add.take() {
                    if measuring {
                        // natural size of the contents (stretching widgets take only what
                        // they need), drawn invisibly; two frames so fonts have settled
                        let r = ui.scope_builder(
                            egui::UiBuilder::new().sizing_pass().invisible(),
                            |ui| f(ui),
                        );
                        used = r.response.rect.size();
                        ui.ctx().request_repaint();
                    } else {
                        let (room, wide) = (ui.available_height(), ui.available_width());
                        let r = ui.scope(|ui| f(ui));
                        // some rows (nested in a grid) are higher than when measured; only
                        // a few times, as the window system may refuse
                        let more = r.response.rect.height() - room;
                        if matches!(fit, Fit::Content) && more > 0.5 && *frames < 12 {
                            *frames += 1;
                            grow = Some(
                                (egui::vec2(wide.max(r.response.rect.width()), room + more)
                                    + margin)
                                    .ceil(),
                            );
                        }
                    }
                }
            });
            // embedded (screenshot / replay mode): the window's title bar is drawn inside its
            // size, where a native window's is outside
            let title_bar = if ui.ctx().embed_viewports() {
                ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.y + 16.0
            } else {
                0.0
            };
            if let Some(size) = grow {
                let want = egui::vec2(size.x, size.y + title_bar);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::MinInnerSize(want));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
            }
            if measuring {
                *frames += 1;
                let mut need = (used + margin).ceil();
                need.y += title_bar;
                let want = match fit {
                    Fit::Content => need,
                    Fit::Fill(s) => egui::vec2(need.x.max(s[0]), s[1]),
                }
                .min(egui::vec2(1100.0, 800.0))
                .max(egui::vec2(220.0, 90.0));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                let min_h = match fit {
                    Fit::Content => want.y,
                    Fit::Fill(_) => want.y.min(220.0),
                };
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                        want.x, min_h,
                    )));
                if std::env::var_os("RMG_UI_DEBUG_FIT").is_some() {
                    eprintln!("fit {id}: contents {used:?} -> window {want:?}");
                }
            }
            ui.input(|i| i.viewport().close_requested())
        });
    if closed {
        fitted.frames.remove(id);
    }
    closed
}

/// Write a screenshot as PNG (screenshot mode).
fn save_png(img: &egui::ColorImage, path: &std::path::Path) {
    let [w, h] = img.resolution();
    let mut surf = rmg_driver::surface::Surface::new(w, h, [0, 0, 0]);
    for (i, c) in img.pixels().iter().enumerate() {
        let a = c.to_srgba_unmultiplied();
        if let Some(d) = surf.px.get_mut(i * 3..i * 3 + 3) {
            d.copy_from_slice(&a[..3]);
        }
    }
    if let Err(e) = std::fs::write(path, surf.to_png()) {
        eprintln!("rmagic: {}: {e}", path.display());
    }
}

impl App {
    /// macOS: put the menus into the system menu bar (main thread, `NSApplication`
    /// running: the eframe app creator). `RMG_UI_NATIVE_MENU=0` keeps them in the window.
    #[cfg(target_os = "macos")]
    fn init_native_menu(&mut self, ctx: &egui::Context) {
        native_menu::macos::no_window_tabs();
        if std::env::var("RMG_UI_NATIVE_MENU").as_deref() == Ok("0") {
            return;
        }
        let checks = self.checks.clone();
        let checked = |l: &str| checks.get(l).copied().unwrap_or(false);
        match native_menu::macos::NativeMenu::install(&self.menus, &self.menu_texts, &checked, ctx)
        {
            Ok(m) => {
                if std::env::var_os("RMG_UI_DEBUG_MENU").is_some() {
                    eprintln!("rmagic: native menu bar: {} items", m.count);
                }
                self.native = Some(m);
            }
            Err(e) => eprintln!("rmagic: no native menu bar ({e}); the windows show their menus"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    fn init_native_menu(&mut self, _ctx: &egui::Context) {}

    /// True when the menus are in the macOS menu bar (layout windows draw none).
    fn native_menu_active(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.native.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// The macOS menu bar each frame: run chosen items (as clicks on the egui entries) and
    /// show the current state of the check items.
    #[cfg(target_os = "macos")]
    fn native_frame(&mut self, ctx: &egui::Context) {
        let picks = match &self.native {
            Some(m) => m.picks(),
            None => return,
        };
        for p in picks {
            if let menus::Pick::Check(label, on) = &p {
                self.checks.insert(label.clone(), *on);
            }
            self.menu_pick(ctx, p);
        }
        if let Some(m) = &self.native {
            let checks = &self.checks;
            m.sync_checks(&|l: &str| checks.get(l).copied().unwrap_or(false));
        }
    }

    /// Magic's requests for its windows (the `grow`, `over`, `underneath` commands through
    /// GrConfigureWindow / GrOverWindow / GrUnderWindow), applied to the native windows.
    fn window_requests(&mut self, ctx: &egui::Context) {
        let viewport = |wid: i32, main: i32| {
            if wid == main {
                egui::ViewportId::ROOT
            } else {
                egui::ViewportId::from_hash_of(("magic-window", wid))
            }
        };
        let main = self.main.wid;
        for r in rmg_driver::take_window_requests() {
            match r {
                rmg_driver::WindowRequest::Resize(wid, w, h) => {
                    // Magic's frame is the drawing area: keep the menus / palette around it
                    let ppp = ctx.pixels_per_point();
                    let (cw, ch) = self.sizes.get(&wid).copied().unwrap_or((w, h));
                    let id = viewport(wid, main);
                    let cur = ctx.input_for(id, |i| i.viewport().inner_rect.map(|r| r.size()));
                    let chrome = cur
                        .map(|c| c - egui::vec2(cw as f32 / ppp, ch as f32 / ppp))
                        .unwrap_or(egui::Vec2::ZERO)
                        .max(egui::Vec2::ZERO);
                    let want = egui::vec2(w as f32 / ppp, h as f32 / ppp) + chrome;
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::InnerSize(want));
                }
                rmg_driver::WindowRequest::Raise(wid) => {
                    ctx.send_viewport_cmd_to(viewport(wid, main), egui::ViewportCommand::Focus);
                }
                rmg_driver::WindowRequest::Lower(wid) => {
                    // winit cannot send a window behind the others: bring another rMagic
                    // window to the front instead
                    let other = std::iter::once(main)
                        .chain(self.extra.iter().map(|v| v.wid))
                        .find(|w| *w != wid && *w >= 0);
                    if let Some(o) = other {
                        ctx.send_viewport_cmd_to(viewport(o, main), egui::ViewportCommand::Focus);
                    }
                }
            }
        }
    }

    /// Follow Magic's windows: drop views of closed windows, show new ones, promote a
    /// layout window to the main window when the main one was closed.
    fn sync_views(&mut self) {
        let snapshot: Vec<(i32, String)> = match self.frames.lock() {
            Ok(f) => {
                let mut v: Vec<(i32, String)> =
                    f.iter().map(|(k, f)| (*k, f.client.clone())).collect();
                v.sort();
                v
            }
            Err(_) => return,
        };
        let alive = |wid: i32| snapshot.iter().any(|(k, _)| *k == wid);
        self.extra.retain(|v| alive(v.wid));
        if self.main.wid >= 0 && !alive(self.main.wid) {
            self.main = match self.extra.iter().position(View::is_layout) {
                Some(i) => self.extra.remove(i),
                None => View::new(-1, "layout"),
            };
        }
        for (wid, client) in &snapshot {
            let known = *wid == self.main.wid || self.extra.iter().any(|v| v.wid == *wid);
            if known || client.is_empty() {
                continue;
            }
            if self.main.wid < 0 && client == "layout" {
                self.main = View::new(*wid, client);
            } else {
                self.extra.push(View::new(*wid, client));
            }
        }
        // the Options menu's window checks follow the windows
        let has = |c: &str| snapshot.iter().any(|(_, k)| k == c);
        self.checks.insert("Netlist Window".into(), has("netlist"));
        self.checks.insert("Colormap Window".into(), has("color"));
        if !alive(self.active) {
            self.active = self.main.wid;
        }
    }

    /// Draw a window: a layout window gets the menus, palette and status bar (as Tk's
    /// wrapper frame); every window gets Magic's drawing with input.
    fn frame_ui(&mut self, ui: &mut egui::Ui, v: &mut View) {
        let ctx = ui.ctx().clone();
        let wid = v.wid;
        if v.is_layout() {
            let mut pick = None;
            if !self.native_menu_active() {
                egui::Panel::top(format!("menubar{wid}")).show(ui, |ui| {
                    pick = menus::bar(ui, &self.menus, &mut self.checks, &self.menu_texts);
                });
            }
            if let Some(p) = pick {
                self.active = wid;
                self.menu_pick(&ctx, p);
            }
            self.palette.active = self.managers.layers.active.clone();
            if self.palette.show && wid >= 0 {
                if self.palette.entries.is_empty() || self.palette.stale(&ctx) {
                    self.palette.build(&self.magic, &ctx);
                }
                let mut out = (None, None);
                // the width fits the contents of each layout (a new panel id when that
                // width changes, e.g. another tech, so the fitted width is applied)
                let fit_w = self.palette.width(ui, ui.available_height());
                egui::Panel::right(format!(
                    "palette{wid}-{:?}-{}-{}",
                    self.palette.mode, self.palette.group, fit_w as i32
                ))
                .resizable(true)
                .default_size(fit_w)
                .min_size(GRID_MIN_W)
                .show(ui, |ui| {
                    out = self.palette.ui(ui);
                });
                if let Some(name) = out.1 {
                    self.message = name;
                }
                if let Some(cmd) = out.0 {
                    self.active = wid;
                    let rebuild = cmd.starts_with("tech lock") || cmd.starts_with("tech unlock");
                    self.run_tcl(&cmd);
                    if rebuild {
                        self.palette.build(&self.magic, &ctx);
                    }
                }
            }
            let mut list_errors = false;
            egui::Panel::bottom(format!("status{wid}")).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // wrapper.tcl's title bar: caption, position (cursor over the layout,
                    // else the box), message; the DRC light at the right
                    let caption = if !v.caption.is_empty() {
                        v.caption.as_str()
                    } else if v.title.is_empty() {
                        "rMagic"
                    } else {
                        &v.title
                    };
                    ui.label(caption);
                    let pos = match &self.cursor_text {
                        Some((w, _, t)) if *w == wid && !t.is_empty() => t.as_str(),
                        _ => v.boxtext.as_str(),
                    };
                    if !pos.is_empty() {
                        ui.separator();
                        ui.monospace(pos);
                    }
                    if !self.message.is_empty() && wid == self.active {
                        ui.separator();
                        ui.label(&self.message);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (light, text, tip) = drc_status(&self.drc.0, self.drc.1);
                        // right to left: the text, then the light before it
                        let color = light.unwrap_or(ui.visuals().weak_text_color());
                        let text = egui::Label::new(egui::RichText::new(text).color(color))
                            .selectable(false)
                            .sense(egui::Sense::click());
                        let label = ui.add(text).on_hover_text(tip);
                        let (r, lamp) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::click());
                        list_errors = label.clicked() || lamp.clicked();
                        match light {
                            Some(c) => ui.painter().circle_filled(r.center(), 5.0, c),
                            // off: an unlit lamp
                            None => ui.painter().circle_stroke(
                                r.center(),
                                4.5,
                                egui::Stroke::new(1.5, ui.visuals().weak_text_color()),
                            ),
                        };
                    });
                });
            });
            if list_errors {
                self.active = wid;
                self.menu_pick(&ctx, menus::Pick::Action("window:drcmgr".into()));
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                if wid < 0 {
                    ui.centered_and_justified(|ui| {
                        ui.label("No layout window. Window > New opens one.");
                    });
                    return;
                }
                let avail = ui.available_size();
                let ppp = ctx.pixels_per_point();
                let (pw, ph) = (
                    (avail.x * ppp).round() as i32,
                    (avail.y * ppp).round() as i32,
                );
                if pw > 10 && ph > 10 && (pw, ph) != v.sent {
                    let first = v.sent == (0, 0);
                    v.sent = (pw, ph);
                    self.sizes.insert(wid, (pw, ph));
                    let _ = self.magic.run(move || rmg_driver::reframe(wid, pw, ph));
                    if first && v.is_layout() {
                        // fit the cell to the window once it has its real size
                        let _ = self
                            .magic
                            .run(move || rmg_driver::set_point(wid, pw / 2, ph / 2));
                        let _ = self.magic.eval("view");
                    }
                }
                if Self::upload(&self.frames, &ctx, v) {
                    self.pace.busy();
                }
                let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
                if v.is_layout() && ctx.viewport_id() == egui::ViewportId::ROOT {
                    self.canvas = Some((wid, rect, pw, ph));
                }
                if resp.hovered() {
                    // Magic's tool cursor (box crosshair, wiring arrow, pick hand, ...)
                    ctx.set_cursor_icon(input::cursor_icon(rmg_driver::cursor()));
                }
                // input goes to Magic only when no dialog covers the canvas and no text
                // field wants the keyboard
                if self.dialog.is_none() {
                    self.handle_input(&ctx, wid, rect, ph, resp.hovered());
                }
                if let Some(t) = &v.tex {
                    let size = egui::vec2(
                        t.resolution()[0] as f32 / ppp,
                        t.resolution()[1] as f32 / ppp,
                    );
                    ui.painter().image(
                        t.id(),
                        egui::Rect::from_min_size(rect.min, size),
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                if let Some(b) = v.tool_box {
                    let p = ui.painter().with_clip_rect(rect);
                    self.box_style.draw(&p, rect.min, ppp, b);
                }
            });
    }

    /// The other Magic windows, each in its own native window. Closing one closes the
    /// Magic window (`closewindow`).
    fn extra_windows(&mut self, ctx: &egui::Context) {
        let mut views = std::mem::take(&mut self.extra);
        let mut close = Vec::new();
        for v in views.iter_mut() {
            let title = match v.client.as_str() {
                "layout" if !v.title.is_empty() => v.title.clone(),
                "layout" => format!("rMagic — window {}", v.wid),
                "netlist" => "Netlist".to_string(),
                "color" => "Colormap".to_string(),
                c => c.to_string(),
            };
            let size = match v.client.as_str() {
                "layout" => [900.0, 650.0],
                "netlist" => [360.0, 520.0],
                _ => [520.0, 420.0],
            };
            let builder = egui::ViewportBuilder::default()
                .with_icon(icon::data())
                .with_title(title)
                .with_inner_size(size);
            let id = egui::ViewportId::from_hash_of(("magic-window", v.wid));
            let closed = ctx.show_viewport_immediate(id, builder, |ui, _| {
                self.frame_ui(ui, v);
                ui.input(|i| i.viewport().close_requested())
            });
            if closed {
                close.push(v.wid);
            }
        }
        // windows opened while drawing (Window ▸ New from a second window) were added to
        // self.extra by nothing yet: sync_views picks them up next frame
        views.append(&mut self.extra);
        self.extra = views;
        for wid in close {
            self.active = wid;
            self.run_tcl(&format!("closewindow {wid}"));
        }
    }

    /// Window titles: the cell shown in each layout window.
    /// Show the layers of the present technology, whatever changed it: opening a cell of
    /// another technology does, as well as `tech load`.
    fn follow_tech(&mut self, ctx: &egui::Context) {
        let Ok(r) = self.magic.ask("tech filename") else {
            return;
        };
        let file = r.result.trim();
        if !r.ok() || file == self.palette_tech {
            return;
        }
        self.palette_tech = file.to_string();
        self.palette.order = None;
        self.palette.build(&self.magic, ctx);
    }

    /// The pointer in layout window `wid` (pixels, y up): where it is now, else where the
    /// window last got a click or key, else the middle.
    fn pointer_in(&self, wid: i32) -> (i32, i32) {
        self.cursor_text
            .as_ref()
            .map(|c| (c.0, c.1))
            .into_iter()
            .chain(self.last_input)
            .find(|(w, _)| *w == wid)
            .map(|(_, at)| at)
            .unwrap_or_else(|| {
                let (w, h) = self.sizes.get(&wid).copied().unwrap_or((2, 2));
                (w / 2, h / 2)
            })
    }

    fn update_titles(&mut self) {
        let wids: Vec<i32> = std::iter::once(&self.main)
            .chain(self.extra.iter())
            .filter(|v| v.is_layout() && v.wid >= 0)
            .map(|v| v.wid)
            .collect();
        let active = self.active;
        for wid in wids {
            let _ = self.magic.run(move || rmg_driver::set_point(wid, 1, 1));
            let cell = self
                .magic
                .ask("cellname list window")
                .map(|r| r.result.trim().to_string())
                .unwrap_or_default();
            let t = format!("rMagic — {cell}");
            // caption, box, DRC state, count and number of checks (tkreplace.tcl ::rmg::status)
            let st: Vec<String> = self
                .magic
                .ask("join [::rmg::status] \x1f")
                .ok()
                .filter(|r| r.ok())
                .map(|r| r.result.split('\x1f').map(String::from).collect())
                .unwrap_or_default();
            if let [cap, bx, state, count, gen] = st.as_slice() {
                if wid == active {
                    let drc = &mut self.managers.drc;
                    drc.follow(wid, &cell, gen, state == "busy");
                }
                self.drc = (state.clone(), count.parse().unwrap_or(0));
                // also when a script or the console switched it
                self.checks.insert("Auto DRC".into(), state != "off");
                let v = if self.main.wid == wid {
                    Some(&mut self.main)
                } else {
                    self.extra.iter_mut().find(|v| v.wid == wid)
                };
                if let Some(v) = v {
                    v.caption = cap.clone();
                    v.boxtext = bx.clone();
                }
            }
            if self.main.wid == wid {
                self.main.title = t;
            } else if let Some(v) = self.extra.iter_mut().find(|v| v.wid == wid) {
                v.title = t;
            }
        }
        // leave Magic's pointer where the user's is, for commands typed in the console that
        // look under it (`erase $`, `select`)
        let (x, y) = self.pointer_in(active);
        let _ = self.magic.run(move || rmg_driver::set_point(active, x, y));
    }
}

impl eframe::App for App {
    /// Screenshot mode: RMG_UI_HOVER=x,y (points) moves the pointer there from frame 20
    /// on (tests of hover behaviour such as tooltips).
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(r) = self.replay.as_mut() {
            // Shift, Ctrl held: windows report them apart from the clicks and keys too
            let held = r.pending.iter().find_map(|e| match e {
                egui::Event::PointerButton { modifiers, .. }
                | egui::Event::Key { modifiers, .. }
                | egui::Event::MouseWheel { modifiers, .. } => Some(*modifiers),
                _ => None,
            });
            raw.events.extend(held.map(egui::Event::ModifiersChanged));
            raw.events.append(&mut r.pending);
        }
        if self.shot.is_none() || self.frame_nr < 20 || self.frame_nr > 24 {
            return;
        }
        if let Some((x, y)) = std::env::var("RMG_UI_HOVER").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?))
        }) {
            raw.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        icon::settle(&ctx);
        // Cmd+K (Ctrl+K): open / raise the console
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            self.menu_pick(&ctx, menus::Pick::Action("window:console".into()));
        }
        let look = self.pace.start();
        if look {
            self.user_menus(&ctx);
        }
        #[cfg(target_os = "macos")]
        self.native_frame(&ctx);
        self.window_requests(&ctx);
        self.sync_views();
        let mut main = std::mem::take(&mut self.main);
        self.frame_ui(ui, &mut main);
        // the main window may have been replaced while drawing (it was closed)
        if self.main.wid == -1 && self.main.client.is_empty() {
            self.main = main;
        }
        self.extra_windows(&ctx);
        self.console_window(&ctx);
        self.manager_windows(&ctx);
        self.gencell_window(&ctx);
        self.form_window(&ctx);
        self.tool_windows(&ctx);
        self.keybind_window(&ctx);
        self.boxstyle_window(&ctx);
        self.export_window(&ctx);
        self.gds_windows(&ctx);
        self.gds_log_window(&ctx);
        self.mcp_window(&ctx);
        self.view3d_window(&ctx);
        self.about_window(&ctx);
        self.help_windows(&ctx);
        if let Some(d) = self.dialog.as_mut() {
            let title = d.title().to_string();
            let mut outcome = dialogs::Outcome::Open;
            // one window id per dialog kind, so each is fitted to its own contents
            let id = format!("dialog-{title}");
            let fit = match d {
                dialogs::Dialog::File(_) => Fit::Fill([640.0, 460.0]),
                _ => Fit::Content,
            };
            if show_window(&ctx, &id, &title, fit, &mut self.fitted, |ui| {
                outcome = d.show(ui)
            }) {
                outcome = dialogs::Outcome::Cancel; // window closed
            }
            if matches!(outcome, dialogs::Outcome::Browse) {
                outcome = match d {
                    dialogs::Dialog::File(f) => f.browse().map(dialogs::Outcome::Run),
                    _ => None,
                }
                .unwrap_or(dialogs::Outcome::Open);
            }
            match outcome {
                dialogs::Outcome::Open | dialogs::Outcome::Browse => {}
                dialogs::Outcome::Cancel => {
                    self.dialog = None;
                    let _ = self.magic.ask("::rmg::answer_none");
                }
                dialogs::Outcome::Run(tcl) if tcl.starts_with(dialogs::EXPORT) => {
                    self.dialog = None;
                    let path = std::path::PathBuf::from(&tcl[dialogs::EXPORT.len()..]);
                    self.message = self.export.save(
                        &self.magic.handle(),
                        self.active,
                        self.box_style.color,
                        &path,
                    );
                }
                dialogs::Outcome::Run(tcl) if tcl.starts_with(dialogs::TECH) => {
                    let name = self.dialog.as_ref().map_or("", |d| d.text());
                    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_string();
                    self.dialog = None;
                    if let Some(c) = self.managers.tech.choose_file(&name, &tcl) {
                        self.change_tech(&ctx, &c);
                    }
                }
                dialogs::Outcome::Run(tcl) => {
                    let quit_after =
                        matches!(self.dialog, Some(dialogs::Dialog::ConfirmQuit { .. }));
                    self.dialog = None;
                    self.run_tcl(&tcl);
                    if quit_after {
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Close,
                        );
                    }
                }
                dialogs::Outcome::Quit => {
                    self.dialog = None;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            }
        }
        if self.main.title.is_empty() || look || std::mem::take(&mut self.status_dirty) {
            self.update_titles();
            self.follow_tech(&ctx);
            self.update_menu_keys(&ctx);
        }
        self.fitted.end_frame();
        self.screenshot(&ctx);
        self.replay_frame(&ctx);
        // (screenshots and replays count frames)
        if self.drc.0 == "busy" || self.shot.is_some() || self.replay.is_some() {
            self.pace.busy();
        }
        ctx.request_repaint_after(self.pace.next());
    }
}
