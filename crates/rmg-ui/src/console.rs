// SPDX-License-Identifier: MIT
//! The console (P5-5): replaces Magic's Tk console (tkcon, `console.tcl`, `tkshell.tcl`,
//! wrapper.tcl's "Window Command Entry").
//!
//! - A log of everything Magic prints (`TxPrintf` / `puts` normal, `TxError` / `puts stderr`
//!   red), the commands typed and their results (errors red).
//! - A command line: Enter runs it as Tcl (Magic's commands are Tcl commands); a command
//!   that is not complete yet (`info complete`) continues on the next line. Up/Down walk
//!   the history, Tab completes command names (first word) and file names (other words).
//! - Its own window ("rMagic console"), as tkcon is a window of its own; closing it hides
//!   it (Options ▸ Window Command Entry or `:` in the layout shows it again).
//! - Interactive macros (`:` in the default .magicrc) put their text on the command line
//!   and focus it, as Magic's Tk driver does; the command then runs with Magic's pointer in
//!   the window the key was pressed in. Escape cancels the command and returns to the layout.

use eframe::egui;
use rmg_core::{Magic, Stream};

/// Kind of a log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// a command typed by the user
    Cmd,
    /// stdout
    Out,
    /// stderr
    Err,
    /// a command's result
    Result,
    /// a command's error
    Error,
    /// this line of the start-up logo
    Logo(usize),
}

/// Lines kept in the log.
const MAX_LINES: usize = 5000;

/// Where a command came from: the window and point of an interactive macro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// Magic window id
    pub wid: i32,
    /// window pixels, y up
    pub x: i32,
    /// window pixels, y up
    pub y: i32,
}

/// The console state.
#[derive(Default)]
pub struct Console {
    /// shown
    pub show: bool,
    log: Vec<(Kind, String)>,
    line: String,
    /// lines of a command that is not complete yet
    pending: String,
    history: Vec<String>,
    /// position while walking the history (None = editing a new line)
    hist_pos: Option<usize>,
    /// give the command line the keyboard focus next frame
    focus: bool,
    /// raise the console window next frame
    pub raise: bool,
    /// the window an interactive macro came from
    point: Option<Point>,
    /// scroll the log to the end next frame
    scroll: bool,
}

/// What the console asks the app to do after a frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// a command ran (the app refreshes title, palette, ...)
    pub ran: Option<String>,
    /// give the keyboard back to the layout
    pub leave: bool,
    /// save the log to a file (after drawing: the system's file window waits)
    pub save: bool,
}

/// Write `text` to `path`; a file that exists is replaced only with `force`.
fn write_new(path: &std::path::Path, text: &str, force: bool) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    if force {
        return std::fs::write(path, text).map_err(cannot);
    }
    let mut f = match std::fs::File::create_new(path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "{} exists; add -force to replace it",
                path.display()
            ))
        }
        r => r.map_err(cannot)?,
    };
    std::io::Write::write_all(&mut f, text.as_bytes()).map_err(cannot)
}

/// `text` without the lines `magic::tool` prints at each change of the tool, also several
/// times while Magic starts.
fn without_tool_messages(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|l| {
            !["BOX", "WIRING", "NETLIST", "PICK"]
                .iter()
                .any(|t| l.trim_end() == format!("Switching to {t} tool."))
        })
        .collect()
}

/// Line `i` of the start-up logo in its colours.
fn logo_line(ui: &egui::Ui, i: usize) -> egui::text::LayoutJob {
    use crate::logo::Ink;
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    for (ink, text) in crate::logo::lines().into_iter().nth(i).unwrap_or_default() {
        let color = match ink {
            Ink::Text => ui.visuals().text_color(),
            Ink::Metal => crate::theme::ink(ui, 40, 90, 210),
            Ink::Poly => crate::theme::ink(ui, 200, 30, 30),
            Ink::Diffusion => crate::theme::ink(ui, 20, 130, 50),
        };
        job.append(&text, 0.0, egui::TextFormat::simple(font.clone(), color));
    }
    job
}

impl Console {
    /// A console, shown or hidden.
    pub fn new(show: bool) -> Console {
        Console {
            show,
            ..Default::default()
        }
    }

    /// The log's last `n` lines and the command line being typed (replay checks).
    pub fn text(&self, n: usize) -> String {
        let start = self.log.len().saturating_sub(n);
        let mut t: Vec<&str> = self.log[start..].iter().map(|(_, l)| l.as_str()).collect();
        t.push(&self.line);
        t.join("\n")
    }

    /// The whole log as text.
    fn all(&self) -> String {
        self.log.iter().map(|(_, l)| format!("{l}\n")).collect()
    }

    /// Write the log to a file chosen in the system's file window. Not to be called while
    /// drawing.
    pub fn save(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save console output")
            .add_filter("Text", &["txt"])
            .set_file_name("console.txt")
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, self.all()) {
            Ok(()) => self.push(Kind::Out, &format!("Saved {}", path.display())),
            Err(e) => self.push(
                Kind::Error,
                &format!("cannot write {}: {e}", path.display()),
            ),
        }
    }

    /// `history` (tkreplace.tcl): list the commands typed, or write the log or only the
    /// commands to a file. `request` is `list`, or `save <commands 0|1> <force 0|1> <path>`.
    pub fn history_request(&mut self, request: &str) {
        let mut w = request.splitn(4, ' ');
        if let (Some("save"), Some(commands), Some(force), Some(path)) =
            (w.next(), w.next(), w.next(), w.next())
        {
            let text = if commands == "1" {
                self.history
                    .iter()
                    .filter(|c| c.split_whitespace().next() != Some("history"))
                    .map(|c| format!("{c}\n"))
                    .collect()
            } else {
                self.all()
            };
            let path = std::path::Path::new(path);
            match write_new(path, &text, force == "1") {
                Ok(()) => self.push(Kind::Out, &format!("Saved {}", path.display())),
                Err(e) => self.push(Kind::Error, &e),
            }
            return;
        }
        let list: Vec<String> = (1..)
            .zip(&self.history)
            .map(|(i, c)| format!("{i:>6}  {c}"))
            .collect();
        self.push(Kind::Result, &list.join("\n"));
    }

    /// The log's right-click menu.
    fn menu(&self, ui: &mut egui::Ui, save: &mut bool) {
        if ui.button("Copy All").clicked() {
            ui.ctx().copy_text(self.all());
            ui.close();
        }
        if ui.button("Save Output…").clicked() {
            *save = true;
            ui.close();
        }
    }

    /// Add text to the log, one entry per line.
    pub fn push(&mut self, kind: Kind, text: &str) {
        let text = text.strip_suffix('\n').unwrap_or(text);
        for l in text.split('\n') {
            self.log.push((kind, l.to_string()));
        }
        if self.log.len() > MAX_LINES {
            let cut = self.log.len() - MAX_LINES;
            self.log.drain(..cut);
        }
        self.scroll = true;
    }

    /// Add the start-up logo to the log.
    pub fn logo(&mut self) {
        for (i, line) in crate::logo::lines().into_iter().enumerate() {
            let text: String = line.into_iter().map(|(_, t)| t).collect();
            self.push(Kind::Logo(i), &text);
        }
    }

    /// Add what Magic printed, without its tool messages (the status bar shows the tool).
    pub fn printed(&mut self, text: &str) {
        let text = without_tool_messages(text);
        if !text.is_empty() {
            self.push(Kind::Out, &text);
        }
    }

    /// Move Magic's collected output into the log; false if there was none.
    pub fn collect(&mut self, magic: &Magic) -> bool {
        let output = magic.take_output();
        let any = !output.is_empty();
        for (s, t) in output {
            if s == Stream::Err {
                self.push(Kind::Err, &t);
            } else {
                self.printed(&t);
            }
        }
        any
    }

    /// An interactive macro: show the console, put `text` on the command line, focus it.
    pub fn interactive(&mut self, text: &str, point: Point) {
        self.show = true;
        self.line = text.to_string();
        self.point = Some(point);
        self.focus = true;
        self.raise = true;
    }

    /// Put `text` on the command line, ready to finish (Help ▸ Find Command).
    pub fn prefill(&mut self, text: &str) {
        self.line = text.to_string();
        self.pending.clear();
        self.focus();
    }

    /// Give the command line the keyboard (e.g. Window Command Entry).
    pub fn focus(&mut self) {
        self.show = true;
        self.focus = true;
        self.raise = true;
    }

    /// Escape: erase the command being typed, with the lines of one not complete yet.
    fn cancel(&mut self) {
        self.line.clear();
        self.pending.clear();
        self.hist_pos = None;
        self.point = None;
    }

    /// Run one complete command: echo it, run it (with the macro's point, if any), log
    /// output and result.
    pub fn run(&mut self, magic: &Magic, cmd: &str) {
        self.push(Kind::Cmd, &format!("% {cmd}"));
        if let Some(p) = self.point.take() {
            let _ = magic.run(move || rmg_driver::set_point(p.wid, p.x, p.y));
        }
        let r = magic.eval(cmd);
        self.collect(magic);
        match r {
            Ok(r) if r.ok() => {
                if !r.result.is_empty() {
                    self.push(Kind::Result, &r.result);
                }
            }
            Ok(r) => self.push(Kind::Error, &r.result),
            Err(e) => self.push(Kind::Error, &e.to_string()),
        }
        if self.history.last().map(String::as_str) != Some(cmd) {
            self.history.push(cmd.to_string());
        }
    }

    /// Draw the console (in a bottom panel). Returns what happened.
    pub fn ui(&mut self, ui: &mut egui::Ui, magic: &Magic) -> Outcome {
        let mut out = Outcome::default();
        self.collect(magic);
        let row = ui.text_style_height(&egui::TextStyle::Monospace);
        let log_h = (ui.available_height() - row - 16.0).max(row);
        let scroll = std::mem::take(&mut self.scroll);
        let mut save = false;
        let rect = egui::Rect::from_min_size(
            ui.next_widget_position(),
            egui::vec2(ui.available_width(), log_h),
        );
        // (below the lines, which have the menu too)
        ui.interact(rect, ui.scope_id().with("log"), egui::Sense::click())
            .context_menu(|ui| self.menu(ui, &mut save));
        let mut area = egui::ScrollArea::vertical();
        if scroll {
            // new text: show the end (stick_to_bottom keeps it there while at the end)
            let spacing = ui.spacing().item_spacing.y;
            area = area.vertical_scroll_offset(self.log.len() as f32 * (row + spacing));
        }
        area.max_height(log_h)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show_rows(ui, row, self.log.len(), |ui, range| {
                for (k, t) in &self.log[range] {
                    if let Kind::Logo(i) = k {
                        ui.add(egui::Label::new(logo_line(ui, *i)).selectable(true))
                            .context_menu(|ui| self.menu(ui, &mut save));
                        continue;
                    }
                    let color = match k {
                        Kind::Err | Kind::Error => crate::theme::ink(ui, 200, 30, 30),
                        Kind::Cmd => ui.visuals().strong_text_color(),
                        Kind::Result => crate::theme::ink(ui, 20, 90, 180),
                        Kind::Out | Kind::Logo(_) => ui.visuals().text_color(),
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(t).monospace().color(color))
                            .selectable(true),
                    )
                    .context_menu(|ui| self.menu(ui, &mut save));
                }
            });
        out.save = save;
        ui.horizontal(|ui| {
            let prompt = if !self.pending.is_empty() {
                ">"
            } else if self.point.is_some() {
                ":"
            } else {
                "%"
            };
            ui.label(egui::RichText::new(prompt).monospace());
            let id = egui::Id::unique("rmg-console-line");
            // Tab and the arrows are ours, not egui's focus navigation
            let focused = ui.memory(|m| m.has_focus(id));
            let (tab, up, down, esc, enter) = ui.input_mut(|i| {
                if !focused {
                    return (false, false, false, false, false);
                }
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            if up || down {
                self.walk_history(up);
            }
            if tab {
                self.complete(magic);
            }
            let edit = egui::TextEdit::singleline(&mut self.line)
                .id(id)
                .font(egui::TextStyle::Monospace)
                .desired_width(ui.available_width() - SEND_WIDTH - ui.spacing().item_spacing.x)
                .lock_focus(true);
            let r = ui.add(edit);
            let some = !self.line.trim().is_empty() || !self.pending.is_empty();
            let send = send_button(ui, some, r.rect.height()).clicked();
            if self.focus {
                r.request_focus();
                if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                    let end = egui::text::CCursor::new(self.line.chars().count());
                    st.cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                    st.store(ui.ctx(), id);
                }
                self.focus = false;
            }
            if esc {
                self.cancel();
                r.surrender_focus();
                out.leave = true;
            }
            if send || (enter && (r.lost_focus() || r.has_focus())) {
                let line = std::mem::take(&mut self.line);
                let cmd = if self.pending.is_empty() {
                    line
                } else {
                    format!("{}\n{line}", self.pending)
                };
                let os = magic.ask("set ::RMAGIC_OS").ok().filter(|r| r.ok());
                let cmd = rmg_core::paths::typed(&cmd, os.as_ref().map(|r| r.result.trim()));
                self.hist_pos = None;
                if cmd.trim().is_empty() {
                    self.pending.clear();
                } else if complete(magic, &cmd) {
                    self.pending.clear();
                    self.run(magic, &cmd);
                    out.ran = Some(cmd);
                } else {
                    self.pending = cmd;
                }
                self.focus = self.point.is_none();
                if self.focus {
                    r.request_focus();
                } else {
                    out.leave = true;
                }
            }
        });
        out
    }

    fn walk_history(&mut self, up: bool) {
        if self.history.is_empty() {
            return;
        }
        let n = self.history.len();
        self.hist_pos = match (self.hist_pos, up) {
            (None, true) => Some(n - 1),
            (Some(0), true) => Some(0),
            (Some(i), true) => Some(i - 1),
            (Some(i), false) if i + 1 < n => Some(i + 1),
            (_, false) => None,
        };
        self.line = self
            .hist_pos
            .map(|i| self.history[i].clone())
            .unwrap_or_default();
        self.focus = true;
    }

    /// Tab: complete the word before the cursor (the end of the line).
    fn complete(&mut self, magic: &Magic) {
        let (head, word) = split_last_word(&self.line);
        let first = head.trim().is_empty();
        let script = if first {
            format!(
                "join [lsort -unique [info commands {}]] \\n",
                glob_quote(word)
            )
        } else {
            format!(
                "join [lsort [glob -nocomplain -- {}]] \\n",
                glob_quote(word)
            )
        };
        let list = magic.ask(&script).map(|r| r.result).unwrap_or_default();
        let cands: Vec<&str> = list.lines().filter(|c| !c.is_empty()).collect();
        let Some(common) = common_prefix(&cands) else {
            return;
        };
        if cands.len() == 1 {
            self.line = format!("{head}{common} ");
        } else {
            if common.len() > word.len() {
                self.line = format!("{head}{common}");
            }
            let shown: Vec<&str> = cands.iter().take(60).copied().collect();
            let more = if cands.len() > 60 { " ..." } else { "" };
            self.push(Kind::Out, &format!("{}{more}", shown.join("  ")));
        }
        self.focus = true;
    }
}

/// True when `cmd` is a complete Tcl command (`info complete`).
fn complete(magic: &Magic, cmd: &str) -> bool {
    // unbalanced braces: incomplete (and cannot be brace-quoted for `info complete`)
    if !braces_balanced(cmd) {
        return false;
    }
    magic
        .ask(&format!("info complete {{{cmd}}}"))
        .map(|r| r.result.trim() == "1")
        .unwrap_or(true)
}

fn braces_balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut esc = false;
    for c in s.chars() {
        match (esc, c) {
            (true, _) => esc = false,
            (false, '\\') => esc = true,
            (false, '{') => depth += 1,
            (false, '}') => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && !esc
}

/// Split a line into everything up to the last word and the last word.
fn split_last_word(line: &str) -> (&str, &str) {
    let i = line
        .rfind(|c: char| c.is_whitespace() || c == '[' || c == ';')
        .map_or(0, |i| i + 1);
    (&line[..i], &line[i..])
}

/// The brace-quoted Tcl glob pattern matching words that start with `s`.
fn glob_quote(s: &str) -> String {
    let mut q = String::new();
    for c in s.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\' | '{' | '}') {
            q.push('\\');
        }
        q.push(c);
    }
    format!("{{{q}*}}")
}

fn common_prefix<'a>(c: &[&'a str]) -> Option<&'a str> {
    let first = *c.first()?;
    let mut n = first.len();
    for s in &c[1..] {
        n = n.min(
            first
                .char_indices()
                .zip(s.chars())
                .find(|((_, a), b)| a != b)
                .map_or(n.min(s.len()), |((i, _), _)| i),
        );
    }
    while !first.is_char_boundary(n) {
        n -= 1;
    }
    Some(&first[..n])
}

/// Width of the Send button.
const SEND_WIDTH: f32 = 32.0;

/// The button at the end of the command line: a paper plane, drawn (fonts may lack one).
fn send_button(ui: &mut egui::Ui, enabled: bool, height: f32) -> egui::Response {
    let r = ui
        .add_enabled(
            enabled,
            egui::Button::new("").min_size(egui::vec2(SEND_WIDTH, height)),
        )
        .on_hover_text("Send the command (Enter)");
    let color = if enabled {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let (c, s) = (r.rect.center(), height.min(20.0) * 0.32);
    let at = |x: f32, y: f32| c + egui::vec2(x, y) * s;
    for wing in [-1.0, 1.0] {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![at(1.2, 0.0), at(-1.0, wing), at(-0.6, 0.12 * wing)],
            color,
            egui::Stroke::NONE,
        ));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_messages_are_left_out() {
        let mut c = Console::new(true);
        c.printed("Switching to WIRING tool.\nroot cell\n\nSwitching to BOX tool.\r\n");
        c.printed("Switching to PICK tool.\n");
        c.printed("Switching to BOX tool. No\n");
        assert_eq!(c.all(), "root cell\n\nSwitching to BOX tool. No\n");
    }

    #[test]
    fn history_is_saved_to_a_file() {
        let dir = std::env::temp_dir().join(format!("rmg history {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        let file = dir.join("log 1.txt");
        let read = || std::fs::read_to_string(&file).expect("file");
        let mut c = Console {
            history: vec!["box 0 0 4 4".into(), "history save x".into()],
            ..Default::default()
        };
        c.push(Kind::Cmd, "% box 0 0 4 4");
        c.history_request(&format!("save 0 0 {}", file.display()));
        assert_eq!(read(), "% box 0 0 4 4\n");
        // a file that exists stays, unless forced
        c.history_request(&format!("save 1 0 {}", file.display()));
        assert_eq!(read(), "% box 0 0 4 4\n");
        assert!(c.text(1).contains("-force"), "{}", c.text(1));
        c.history_request(&format!("save 1 1 {}", file.display()));
        assert_eq!(read(), "box 0 0 4 4\n");
        c.history_request("list");
        assert!(c.text(2).contains("1  box 0 0 4 4"), "{}", c.text(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_send_button_is_clicked_only_with_a_command() {
        use egui::{pos2, Event, PointerButton};
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            let mut at = pos2(0.0, 0.0);
            let mut clicked = false;
            for step in 0..4 {
                let button = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                let events = match step {
                    0 => vec![],
                    1 => vec![Event::PointerMoved(at)],
                    2 => vec![button(true)],
                    _ => vec![button(false)],
                };
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let r = send_button(ui, enabled, 20.0);
                    at = r.rect.center();
                    clicked |= r.clicked();
                });
                out.textures_delta.clear();
            }
            assert_eq!(clicked, enabled);
        }
    }

    #[test]
    fn escape_erases_the_command_being_typed() {
        let mut c = Console::new(true);
        c.interactive("paint ", Point { wid: 1, x: 2, y: 3 });
        c.pending = "foreach i {1 2} {".into();
        c.hist_pos = Some(0);
        c.cancel();
        assert_eq!((c.line.as_str(), c.pending.as_str()), ("", ""));
        assert_eq!((c.hist_pos, c.point), (None, None));
    }

    #[test]
    fn helpers() {
        assert_eq!(split_last_word("paint m"), ("paint ", "m"));
        assert_eq!(split_last_word("box"), ("", "box"));
        assert_eq!(split_last_word("set a [cellna"), ("set a [", "cellna"));
        assert_eq!(common_prefix(&["select", "selectall", "sel"]), Some("sel"));
        assert_eq!(common_prefix(&["load"]), Some("load"));
        assert_eq!(common_prefix(&[]), None);
        assert!(braces_balanced("proc a {} {puts x}"));
        assert!(!braces_balanced("proc a {} {"));
        assert!(!braces_balanced("}"));
        assert_eq!(glob_quote("a*b"), "{a\\*b*}");
    }

    #[test]
    fn history_walk() {
        let mut c = Console {
            history: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        c.walk_history(true);
        assert_eq!(c.line, "b");
        c.walk_history(true);
        c.walk_history(true);
        assert_eq!(c.line, "a");
        c.walk_history(false);
        assert_eq!(c.line, "b");
        c.walk_history(false);
        assert_eq!(c.line, "");
    }
}
