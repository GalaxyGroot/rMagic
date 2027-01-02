// SPDX-License-Identifier: MIT
//! Input replay for GUI checks (`RMG_UI_EVENTS=<script>`, results in `RMG_UI_EVENTS_OUT`).
//!
//! A script of pointer moves, clicks, keys and text is fed into the app as egui input
//! events (the path real mouse and keyboard input takes: egui → `handle_input` → Magic's
//! macros and tools.tcl), with Tcl checks and screenshots in between. It covers what the
//! manual GUI checklist checks by hand, without screen-recording or accessibility rights.
//!
//! One step per line (`#` starts a comment):
//!
//! | step | meaning |
//! |---|---|
//! | `wait N` | let N frames pass |
//! | `move FX FY` | pointer to a fraction (0..1) of the main layout canvas, from top-left |
//! | `at X Y` | pointer onto layout coordinates X Y (found with Magic's `cursor`) |
//! | `click left\|middle\|right [shift] [ctrl]` | a button press (and release) at the pointer |
//! | `key NAME [shift] [ctrl]` | a key (egui name: `A`, `Space`, `Enter`, `Escape`, ...) |
//! | `wheel DX DY [cmd] [shift]` | mouse-wheel lines at the pointer (+DY: content down = scroll up) |
//! | `text STRING` | typed text (each character as a keypress), e.g. `text :` |
//! | `tcl SCRIPT` | run Tcl (setup) |
//! | `expect NAME SCRIPT == VALUE` | run Tcl; PASS when the result is VALUE (`~=`: contains) |
//! | `menu action:NAME` / `menu check:LABEL` / `menu item:TITLE/LABEL` | pick a menu entry, as a click on it |
//! | `ui keybind-capture` / `ui keybind-set CMD` | Key Bindings: "Press key…"; type CMD as the command and press Set |
//! | `ui box-style LINES` | Box Style: `color #00aa3c;thickness thick` |
//! | `ui export WORDS` / `ui export-to FILE` | Export window: choose (`a4 landscape grid`); write FILE |
//! | `ui gds-write WHAT` / `ui gds-read WHAT` | the GDS windows: `file PATH`, `cell NAME`, `rename`, ...; `go` writes or reads |
//! | `ui form OPTION=VALUE` / `ui form apply\|ok\|undo\|close` | the settings window of a layout tool |
//! | `ui drc-next` / `ui drc-previous` | DRC Manager: Next, Previous |
//! | `ui drc-explain` / `ui drc-ignore` | DRC Manager: explain, or ignore, the error shown |
//! | `ui find WORDS` | Find Command: type WORDS |
//! | `ui tech NAME` / `ui tech-yes NAME` | Tech Manager: choose NAME (and confirm); `ui tech-open`: Open technology file |
//! | `expect NAME ui:Q == VALUE` | the app's own state: `console`, `console-shown`, `cellmgr`, `windows`, `dialog`, `dialog-text`, `status-caption`, `status-box`, `status-pos`, `drc`, `drc-text`, `view3d`, `gencell`, `form`, `keybind`, `keybind-key`, `find`, `layers`, `techs`, `quickstart`, `message`, `open` (rMagic's own windows), `check LABEL`, `menu-key TITLE > LABEL` |
//! | `close WID\|console\|ID` | close a window as its close button does |
//! | `embed on\|off` | draw tool windows inside the main window (for screenshots) |
//! | `shot NAME` | screenshot of the main window to `NAME.png` |
//! | `shot-magic WID\|last NAME` | a Magic window's own pixels (any native window) to `NAME.png` |
//! | `quit` | close rMagic |

use eframe::egui;

/// A mouse button and modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    /// the button
    pub button: egui::PointerButton,
    /// modifiers held
    pub mods: egui::Modifiers,
}

/// One step of a script.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// let frames pass
    Wait(u32),
    /// pointer to a fraction of the canvas
    Move(f32, f32),
    /// pointer onto layout coordinates
    At(f64, f64),
    /// a click at the pointer
    Click(Press),
    /// a key
    Key(egui::Key, egui::Modifiers),
    /// mouse-wheel lines
    Wheel(f32, f32, egui::Modifiers),
    /// typed text
    Text(String),
    /// Tcl to run
    Tcl(String),
    /// a check: name, script, expected value, contains (else equal)
    Expect(String, String, String, bool),
    /// a menu pick (`action:...` or `check:...`)
    Menu(String),
    /// a button in one of rMagic's own windows (`keybind-capture`, `keybind-set CMD`)
    Ui(String),
    /// close a window (Magic window id, `console`, or a tool window id)
    Close(String),
    /// tool windows inside the main window
    Embed(bool),
    /// a screenshot
    Shot(String),
    /// a Magic window's pixels: window (id or `last`), name
    ShotMagic(String, String),
    /// close rMagic
    Quit,
}

fn mods(words: &[&str]) -> Result<egui::Modifiers, String> {
    let mut m = egui::Modifiers::NONE;
    for w in words {
        match *w {
            "shift" => m.shift = true,
            "ctrl" => m.ctrl = true,
            "alt" => m.alt = true,
            "cmd" => {
                m.mac_cmd = cfg!(target_os = "macos");
                m.command = true;
            }
            other => return Err(format!("unknown modifier {other:?}")),
        }
    }
    Ok(m)
}

fn num<T: std::str::FromStr>(w: Option<&&str>, what: &str) -> Result<T, String> {
    w.and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("{what}: number expected"))
}

/// Parse a script; errors name the line.
pub fn parse(script: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (n, raw) in script.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let w: Vec<&str> = rest.split_whitespace().collect();
        let err = |e: String| format!("line {}: {e}: {raw}", n + 1);
        let step = match cmd {
            "wait" => Step::Wait(num(w.first(), "wait").map_err(err)?),
            "move" => Step::Move(
                num(w.first(), "move").map_err(err)?,
                num(w.get(1), "move").map_err(err)?,
            ),
            "at" => Step::At(
                num(w.first(), "at").map_err(err)?,
                num(w.get(1), "at").map_err(err)?,
            ),
            "click" => {
                let button = match w.first().copied() {
                    Some("left") => egui::PointerButton::Primary,
                    Some("middle") => egui::PointerButton::Middle,
                    Some("right") => egui::PointerButton::Secondary,
                    _ => return Err(err("left, middle or right expected".into())),
                };
                Step::Click(Press {
                    button,
                    mods: mods(w.get(1..).unwrap_or_default()).map_err(err)?,
                })
            }
            "key" => {
                let name = w.first().copied().unwrap_or("");
                let key = egui::Key::from_name(name)
                    .ok_or_else(|| err(format!("unknown key {name:?}")))?;
                Step::Key(key, mods(w.get(1..).unwrap_or_default()).map_err(err)?)
            }
            "wheel" => Step::Wheel(
                num(w.first(), "wheel").map_err(err)?,
                num(w.get(1), "wheel").map_err(err)?,
                mods(w.get(2..).unwrap_or_default()).map_err(err)?,
            ),
            "text" => Step::Text(rest.to_string()),
            "tcl" => Step::Tcl(rest.to_string()),
            "expect" => {
                let (name, body) = rest
                    .split_once(' ')
                    .ok_or_else(|| err("expect NAME SCRIPT == VALUE".into()))?;
                let (script, want, contains) = if let Some(s) = body.strip_suffix(" ==") {
                    (s, "", false) // expects an empty result
                } else if let Some((s, v)) = body.rsplit_once(" == ") {
                    (s, v, false)
                } else if let Some((s, v)) = body.rsplit_once(" ~= ") {
                    (s, v, true)
                } else {
                    return Err(err("expect needs == or ~=".into()));
                };
                Step::Expect(
                    name.to_string(),
                    script.trim().to_string(),
                    want.trim().to_string(),
                    contains,
                )
            }
            "menu" => Step::Menu(rest.to_string()),
            "ui" => Step::Ui(rest.to_string()),
            "embed" => Step::Embed(rest == "on"),
            "close" => Step::Close(rest.to_string()),
            "shot" => Step::Shot(rest.to_string()),
            "shot-magic" => {
                let (w, n) = rest
                    .split_once(' ')
                    .ok_or_else(|| err("shot-magic WID NAME".into()))?;
                Step::ShotMagic(w.to_string(), n.trim().to_string())
            }
            "quit" => Step::Quit,
            other => return Err(err(format!("unknown step {other:?}"))),
        };
        steps.push(step);
    }
    Ok(steps)
}

/// A running script.
pub struct Runner {
    /// the steps
    pub steps: Vec<Step>,
    /// next step
    pub next: usize,
    /// frames to wait before the next step
    pub wait: u32,
    /// input events for the next frame (pushed in `raw_input_hook`)
    pub pending: Vec<egui::Event>,
    /// pointer position (points)
    pub pointer: egui::Pos2,
    /// where results go
    pub out: std::path::PathBuf,
    /// result lines (PASS / FAIL / notes)
    pub log: Vec<String>,
    /// a screenshot asked for: its name
    pub shot: Option<String>,
    /// finished (log written)
    pub done: bool,
    /// the watch pause after the last step was taken
    pub paused: bool,
}

impl Runner {
    /// A runner for `steps`, writing to `out`.
    pub fn new(steps: Vec<Step>, out: std::path::PathBuf) -> Runner {
        Runner {
            steps,
            next: 0,
            // let the window settle (first frames size the canvas, Magic fits the view)
            wait: 60,
            pending: Vec::new(),
            pointer: egui::pos2(0.0, 0.0),
            out,
            log: Vec::new(),
            shot: None,
            done: false,
            paused: false,
        }
    }

    /// Record a check's result.
    pub fn check(&mut self, name: &str, got: &str, want: &str, contains: bool) {
        let ok = if contains {
            got.contains(want)
        } else {
            got == want
        };
        let op = if contains { "contains" } else { "==" };
        self.log.push(format!(
            "{} {name}: got {got:?} (expected {op} {want:?})",
            if ok { "PASS" } else { "FAIL" }
        ));
    }

    /// Write `replay.log` (PASS / FAIL lines and a summary); returns the summary.
    pub fn finish(&mut self) -> String {
        let pass = self.log.iter().filter(|l| l.starts_with("PASS")).count();
        let fail = self.log.iter().filter(|l| l.starts_with("FAIL")).count();
        let summary = format!("{pass} passed, {fail} failed");
        let mut text = self.log.join("\n");
        text.push_str(&format!("\n{summary}\n"));
        let _ = std::fs::create_dir_all(&self.out);
        let _ = std::fs::write(self.out.join("replay.log"), text);
        self.done = true;
        summary
    }
}

/// Events for a click at `pos`: press, then release.
pub fn click_events(pos: egui::Pos2, p: Press) -> [egui::Event; 2] {
    let ev = |pressed| egui::Event::PointerButton {
        pos,
        button: p.button,
        pressed,
        modifiers: p.mods,
    };
    [ev(true), ev(false)]
}

/// Events for a key as a keyboard sends them: press, the typed text for a character key
/// without Ctrl / Alt / Cmd (egui's text event), release.
pub fn key_events(key: egui::Key, mods: egui::Modifiers) -> Vec<egui::Event> {
    let ev = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: mods,
    };
    let mut v = vec![ev(true)];
    if !(mods.ctrl || mods.alt || mods.command || mods.mac_cmd) {
        if let Some(t) = key_text(key, mods.shift) {
            v.push(egui::Event::Text(t));
        }
    }
    v.push(ev(false));
    v
}

/// The text a character key types (letters, digits, space).
fn key_text(key: egui::Key, shift: bool) -> Option<String> {
    if key == egui::Key::Space {
        return Some(" ".into());
    }
    let name = key.name();
    let c = name.chars().next()?;
    if name.chars().count() != 1 || !c.is_ascii_alphanumeric() {
        return None;
    }
    Some(
        if shift {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        }
        .to_string(),
    )
}

/// The linear map from window pixels to layout coordinates, from two probes
/// (pixel, layout) at opposite corners; returns the pixel for layout point (x, y).
pub fn layout_to_pixel(
    p0: (i32, i32),
    l0: (f64, f64),
    p1: (i32, i32),
    l1: (f64, f64),
    x: f64,
    y: f64,
) -> Option<(f64, f64)> {
    let sx = (l1.0 - l0.0) / f64::from(p1.0 - p0.0);
    let sy = (l1.1 - l0.1) / f64::from(p1.1 - p0.1);
    if sx == 0.0 || sy == 0.0 || !sx.is_finite() || !sy.is_finite() {
        return None;
    }
    Some((
        f64::from(p0.0) + (x - l0.0) / sx,
        f64::from(p0.1) + (y - l0.1) / sy,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_script() {
        let s = parse(
            "# G1\nwait 5\nmove 0.5 0.25\nat 10 -4\nclick left shift\nkey Space\ntext :\n\
             tcl box 0 0 1 1\nexpect G1 box values == 0 0 1 1\nexpect L what ~= metal1\n\
             menu action:window:new\nembed on\nshot g1\nquit",
        )
        .unwrap_or_default();
        assert_eq!(s.len(), 13);
        assert_eq!(s[1], Step::Move(0.5, 0.25));
        assert_eq!(s[2], Step::At(10.0, -4.0));
        assert!(
            matches!(s[3], Step::Click(Press { button: egui::PointerButton::Primary, mods }) if mods.shift)
        );
        assert_eq!(s[4], Step::Key(egui::Key::Space, egui::Modifiers::NONE));
        assert_eq!(
            s[7],
            Step::Expect("G1".into(), "box values".into(), "0 0 1 1".into(), false)
        );
        assert!(matches!(&s[8], Step::Expect(_, _, _, true)));
        assert!(parse("click up").is_err());
        // a character key also types its text, as a keyboard does
        let ev = key_events(egui::Key::Space, egui::Modifiers::NONE);
        assert!(matches!(&ev[1], egui::Event::Text(t) if t == " "));
        assert_eq!(key_events(egui::Key::A, egui::Modifiers::CTRL).len(), 2);
        assert!(parse("frobnicate").is_err());
    }

    #[test]
    fn maps_layout_to_pixels() {
        // 2 px per unit, layout (0,0) at pixel (100, 50)
        let p = layout_to_pixel(
            (0, 0),
            (-50.0, -25.0),
            (400, 300),
            (150.0, 125.0),
            10.0,
            5.0,
        );
        assert_eq!(p, Some((120.0, 60.0)));
    }

    #[test]
    fn checks_and_logs() {
        let dir = std::env::temp_dir().join(format!("rmg-replay-{}", std::process::id()));
        let mut r = Runner::new(Vec::new(), dir.clone());
        r.check("a", "0 0 1 1", "0 0 1 1", false);
        r.check("b", "x", "y", false);
        r.check("c", "metal1 poly", "poly", true);
        assert_eq!(r.finish(), "2 passed, 1 failed");
        let log = std::fs::read_to_string(dir.join("replay.log")).unwrap_or_default();
        assert!(log.contains("FAIL b") && log.ends_with("2 passed, 1 failed\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
