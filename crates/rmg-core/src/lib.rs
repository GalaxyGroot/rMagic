// SPDX-License-Identifier: MIT
//! Safe API over Magic (docs/spec/02-process-model.md).
//!
//! Magic keeps its state in C globals, so one thread, the *Magic thread*, owns it. Other
//! threads (UI, console, MCP) hold a [`Magic`] handle and send requests; each reply carries
//! the Tcl result and everything Magic printed while handling the request. After every
//! request the Magic thread services pending Tcl events (`after`, file events, idle).
//!
//! Magic checks design rules in such an idle event. By default a reply waits for it, so
//! scripts see finished results. A window asks for [`Magic::background_drc`]: then its
//! replies come first, and the next request interrupts the check, which goes on afterwards.
#![forbid(unsafe_code)]

pub mod paths;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// The result of evaluating a script on the Magic thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Tcl return code (0 = ok, 1 = error, ...).
    pub code: i32,
    /// The interpreter result (the value, or the error message).
    pub result: String,
    /// What was written to stdout while the script ran (Magic's `TxPrintf`, `puts`).
    pub stdout: String,
    /// What was written to stderr (Magic's `TxError`, `puts stderr`).
    pub stderr: String,
}

impl Reply {
    /// True when the Tcl code is `TCL_OK`.
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

/// Errors from the Magic thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Magic failed to start (message from Tcl / magic.tcl).
    Start(String),
    /// No runtime directory with `magic/sys` was found and `CAD_ROOT` is not set.
    NoRuntime,
    /// The Magic thread is gone (it panicked or Magic exited).
    Gone,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Start(m) => write!(f, "Magic failed to start: {m}"),
            Error::NoRuntime => write!(f, "no Magic runtime found (set CAD_ROOT)"),
            Error::Gone => write!(f, "the Magic thread is gone"),
        }
    }
}

impl std::error::Error for Error {}

/// Which stream a piece of [`Magic::take_output`] text was written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// stdout (`TxPrintf`, `puts`)
    Out,
    /// stderr (`TxError`, `puts stderr`)
    Err,
}

/// Everything Magic printed, in order, for a console (enabled by [`Magic::log_output`]).
#[derive(Default)]
struct Log {
    on: AtomicBool,
    text: Mutex<Vec<(Stream, String)>>,
}

impl Log {
    fn push(&self, out: &str, err: &str) {
        if !self.on.load(Ordering::Relaxed) || (out.is_empty() && err.is_empty()) {
            return;
        }
        if let Ok(mut t) = self.text.lock() {
            for (s, v) in [(Stream::Out, out), (Stream::Err, err)] {
                if !v.is_empty() {
                    t.push((s, v.to_string()));
                }
            }
        }
    }
}

enum Request {
    /// a script, whether its reply waits for the events after it, and whether the user
    /// gave it (else it leaves Magic's command count alone)
    Eval(String, bool, bool, Sender<Reply>),
    /// a closure and the channel to signal once it ran and its output was collected
    Run(Box<dyn FnOnce() + Send>, Sender<()>),
    Shutdown,
}

/// The Magic thread's stack. Magic walks the cell hierarchy by recursion, and each level can
/// take 160 KB and more (`BPEnum`): a thread's usual 2 MB end at a dozen levels. Only what
/// is used takes memory.
const STACK: usize = 256 << 20;

/// Handle to the Magic thread. Dropping it stops the request loop (Magic itself is not
/// torn down: C Magic cannot be re-initialized, so a process starts Magic once).
pub struct Magic {
    tx: Sender<Request>,
    thread: Option<JoinHandle<()>>,
    log: Arc<Log>,
    background: Arc<AtomicBool>,
    /// Output Magic printed during start-up (banner, tech file messages, .magicrc), captured
    /// from the very start.
    pub startup: Reply,
}

/// The runtime directory to use as `CAD_ROOT`: `$CAD_ROOT` if set, else `lib/` next to the
/// executable (packages), else `../lib/` (Linux layout), else the source tree's
/// `runtime/` (development builds).
pub fn find_cad_root() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("CAD_ROOT").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(v));
    }
    let has = |p: &Path| p.join("magic/sys").is_dir();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for c in [
                dir.join("lib"),
                dir.join("../lib"),
                dir.join("../share/rmagic"),
                dir.join("../Resources/runtime"), // macOS rMagic.app
            ] {
                if has(&c) {
                    return Some(c);
                }
            }
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime");
    has(&dev).then_some(dev)
}

/// In a release package Tcl's script library (`init.tcl`, ...) ships next to rmagic:
/// `lib/tcl9.0` (Windows zip), `../lib/tcl9.0` (Linux archive) or
/// `../Resources/tcl9.0` (macOS app). Point Tcl at it with `TCL_LIBRARY`, unless that is
/// already set. Call before Magic or any Tcl interpreter starts (rmagic's `main`). Returns
/// the folder used, if any.
pub fn use_bundled_tcl_library() -> Option<PathBuf> {
    if std::env::var_os("TCL_LIBRARY").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let found = [
        dir.join("lib/tcl9.0"),
        dir.join("../lib/tcl9.0"),
        dir.join("../Resources/tcl9.0"),
    ]
    .into_iter()
    .find(|d| d.join("init.tcl").is_file())?;
    // single-threaded here: called at the start of main, before any thread exists
    std::env::set_var("TCL_LIBRARY", &found);
    Some(found)
}

/// Tcl for whoever answers Magic's questions (the window, an MCP client): without it
/// `writeall` saves nothing, `flush` does not ask, and a typed answer is waited for forever.
pub const QUESTIONS: &str = include_str!("questions.tcl");

/// Tcl run once after start-up: capture stdout/stderr through channel transforms so every
/// reply carries what Magic printed. `::rmg::take out|err` returns and clears the text.
const CAPTURE: &str = r#"
namespace eval ::rmg {
    variable out {}
    variable err {}
    proc cap {var cmd handle args} {
        switch -- $cmd {
            initialize { return {initialize finalize write flush} }
            write { append ::rmg::$var [lindex $args 0]; return {} }
            default { return {} }
        }
    }
    proc take {var} {
        flush stdout; flush stderr
        set r [set ::rmg::$var]
        set ::rmg::$var {}
        return $r
    }
}
chan configure stdout -translation lf -encoding utf-8
chan configure stderr -translation lf -encoding utf-8
chan push stdout {::rmg::cap out}
chan push stderr {::rmg::cap err}
"#;

fn run(interp: &rmg_sys::tcl::Interp, script: &str, settle: bool) -> Reply {
    let (code, result) = interp.eval(script);
    if settle {
        interp.do_events();
    }
    let (_, out) = interp.eval("::rmg::take out");
    let (_, err) = interp.eval("::rmg::take err");
    Reply {
        code,
        result,
        stdout: out,
        stderr: err,
    }
}

/// Move output printed outside an `eval` (key macros, Tcl events) to the console log.
fn drain(interp: &rmg_sys::tcl::Interp, log: &Log) {
    if log.on.load(Ordering::Relaxed) {
        let (_, out) = interp.eval("::rmg::take out");
        let (_, err) = interp.eval("::rmg::take err");
        log.push(&out, &err);
    }
}

impl Magic {
    /// Start Magic on its own thread with magic's command-line `args` (without the
    /// program name), e.g. `["-dnull", "-noconsole", "-T", "scmos"]`. Sets `CAD_ROOT`
    /// from [`find_cad_root`] when it is not set. At most once per process.
    pub fn start(args: &[&str]) -> Result<Magic, Error> {
        Magic::start_with_idle(args, Box::new(|| {}))
    }

    /// Like [`Magic::start`], with `idle` run on the Magic thread after every request and
    /// at least every 30 ms (after Tcl events are serviced), e.g. to publish redrawn
    /// pixels to the UI.
    pub fn start_with_idle(args: &[&str], idle: Box<dyn FnMut() + Send>) -> Result<Magic, Error> {
        let cad = find_cad_root().ok_or(Error::NoRuntime)?;
        if std::env::var_os("CAD_ROOT").is_none() {
            std::env::set_var("CAD_ROOT", &cad);
        }
        let mut argv = vec!["rmagic".to_string(), "-nowrapper".to_string()];
        argv.extend(args.iter().map(|s| s.to_string()));
        let (tx, rx) = channel::<Request>();
        let (start_tx, start_rx) = channel::<Result<Reply, Error>>();
        let log = Arc::new(Log::default());
        let log2 = log.clone();
        let background = Arc::new(AtomicBool::new(false));
        let background2 = background.clone();
        let thread = std::thread::Builder::new()
            .name("magic".into())
            .stack_size(STACK)
            .spawn(move || magic_thread(&argv, &rx, &start_tx, idle, &log2, &background2))
            .map_err(|e| Error::Start(e.to_string()))?;
        let startup = start_rx.recv().map_err(|_| Error::Gone)??;
        Ok(Magic {
            tx,
            thread: Some(thread),
            log,
            background,
            startup,
        })
    }

    /// Evaluate a Tcl script on the Magic thread and wait for the reply.
    pub fn eval(&self, script: &str) -> Result<Reply, Error> {
        let settle = !self.background.load(Ordering::Relaxed);
        eval_on(&self.tx, script, settle, true)
    }

    /// As [`Magic::eval`], for a question of the window's own (the title, the pointer's
    /// position): a `select` after it still counts as following the one before it, so
    /// pressing `s` again grows the selection.
    pub fn ask(&self, script: &str) -> Result<Reply, Error> {
        let settle = !self.background.load(Ordering::Relaxed);
        eval_on(&self.tx, script, settle, false)
    }

    /// Whether design rules are checked in the background, as in Magic's own window:
    /// replies from this handle don't wait for the check, and requests interrupt it.
    /// Off at the start. A [`Handle`]'s `eval` always waits.
    pub fn background_drc(&self, on: bool) {
        self.background.store(on, Ordering::Relaxed);
    }

    /// A handle other threads can use to send requests (an MCP server); it does not keep
    /// Magic running when the [`Magic`] is dropped.
    pub fn handle(&self) -> Handle {
        Handle {
            tx: self.tx.clone(),
        }
    }
}

/// A cloneable request handle to the Magic thread (see [`Magic::handle`]).
#[derive(Clone)]
pub struct Handle {
    tx: Sender<Request>,
}

impl Handle {
    /// As [`Magic::eval`].
    pub fn eval(&self, script: &str) -> Result<Reply, Error> {
        eval_on(&self.tx, script, true, true)
    }

    /// As [`Magic::run`].
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, Error> {
        run_on(&self.tx, f)
    }
}

/// Send a request, announced so that it can interrupt a background check.
fn send(tx: &Sender<Request>, r: Request) -> Result<(), Error> {
    rmg_sys::tcl::request_sent();
    tx.send(r).map_err(|_| {
        rmg_sys::tcl::request_taken();
        Error::Gone
    })
}

fn eval_on(tx: &Sender<Request>, script: &str, settle: bool, user: bool) -> Result<Reply, Error> {
    let (rtx, rrx) = channel();
    send(tx, Request::Eval(script.to_string(), settle, user, rtx))?;
    rrx.recv().map_err(|_| Error::Gone)
}

impl Magic {
    /// Run `f` on the Magic thread (where Magic's and the driver's state live) and return
    /// its result, e.g. to read a window's pixels after a redraw.
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, Error> {
        run_on(&self.tx, f)
    }
}

fn run_on<R: Send + 'static>(
    tx: &Sender<Request>,
    f: impl FnOnce() -> R + Send + 'static,
) -> Result<R, Error> {
    // the reply is sent after the Magic thread has collected the output `f` printed,
    // so the caller sees it in `take_output` right away
    let slot = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    let (dtx, drx) = channel();
    let job = Box::new(move || {
        let r = f();
        if let Ok(mut s) = s2.lock() {
            *s = Some(r);
        }
    });
    send(tx, Request::Run(job, dtx))?;
    drx.recv().map_err(|_| Error::Gone)?;
    let r = slot.lock().ok().and_then(|mut s| s.take());
    r.ok_or(Error::Gone)
}

impl Magic {
    /// Start (or stop) collecting everything Magic prints, from any request, key macro or
    /// Tcl event, for [`Magic::take_output`] (a console). Replies still carry their own
    /// output.
    pub fn log_output(&self, on: bool) {
        self.log.on.store(on, Ordering::Relaxed);
    }

    /// The output collected since the last call, in order.
    pub fn take_output(&self) -> Vec<(Stream, String)> {
        self.log
            .text
            .lock()
            .map(|mut t| std::mem::take(&mut *t))
            .unwrap_or_default()
    }
}

impl Drop for Magic {
    fn drop(&mut self) {
        let _ = send(&self.tx, Request::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn magic_thread(
    argv: &[String],
    rx: &Receiver<Request>,
    start: &Sender<Result<Reply, Error>>,
    mut idle: Box<dyn FnMut() + Send>,
    log: &Log,
    background: &AtomicBool,
) {
    // the output capture is installed before Magic's start-up, so the banner and the
    // technology messages are captured too (Magic::startup)
    let interp = match rmg_sys::tcl::create(argv, Some(CAPTURE)) {
        Ok(i) => i,
        Err(e) => {
            let _ = start.send(Err(Error::Start(e)));
            return;
        }
    };
    // what Magic printed while starting (banner, tech file messages, .magicrc)
    let (_, out) = interp.eval("::rmg::take out");
    let (_, err) = interp.eval("::rmg::take err");
    let _ = start.send(Ok(Reply {
        code: 0,
        result: String::new(),
        stdout: out,
        stderr: err,
    }));
    idle();
    loop {
        let request = rx.recv_timeout(std::time::Duration::from_millis(30));
        if request.is_ok() {
            rmg_sys::tcl::request_taken();
        }
        let in_background = background.load(Ordering::Relaxed);
        match request {
            Ok(Request::Eval(script, settle, user, reply)) => {
                let r = if user {
                    run(&interp, &script, settle)
                } else {
                    interp.uncounted(|| run(&interp, &script, settle))
                };
                log.push(&r.stdout, &r.stderr);
                if !settle {
                    idle(); // what the script drew, before the events after it
                }
                let _ = reply.send(r);
            }
            Ok(Request::Run(f, done)) => {
                f();
                if !in_background {
                    interp.do_events();
                }
                drain(&interp, log);
                if in_background {
                    idle();
                }
                let _ = done.send(());
            }
            Ok(Request::Shutdown) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if in_background {
            interp.do_events_until_request();
        } else {
            interp.do_events();
        }
        drain(&interp, log);
        idle();
    }
}
