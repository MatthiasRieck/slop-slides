//! The terminals of the app's windows: shells on a pseudo terminal each, shown in the panel under
//! the slides (src/components/TerminalPanel.tsx). A window may have any number at once; they run
//! side by side, each with threads of its own, so one that is busy never holds up another.
//!
//! What a shell writes goes to the window as it comes, in chunks, and the window says how much it
//! has taken in ([`Terminals::ack`]). While it is behind, the shell waits, as it would on a slow
//! terminal, rather than the app piling up what `yes` writes.
//!
//! A terminal ends when its shell does, when its tab is closed, and with the folder it was opened
//! in: closing that, or the window, ends every terminal of the window.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::error::{Error, Result};

/// How much the window may be behind, in bytes, before it is sent no more.
const UNREAD_MAX: usize = 256 * 1024;

/// How much waits to be sent, in bytes, before the shell is read no further.
const PENDING_MAX: usize = 256 * 1024;

/// How long after its shell ended a terminal is still read. What the shell wrote last is there
/// at once; a program it left in the background keeps the terminal open for as long as it runs.
const LAST_WORDS: Duration = Duration::from_millis(250);

/// How long a shell that was hung up on gets to end by itself.
#[cfg(unix)]
const GRACE: Duration = Duration::from_secs(2);

/// What a terminal tells its window.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// What the shell, or a program in it, wrote. Cut anywhere, also within a character.
    Output(Vec<u8>),
    /// The shell ended, with this exit code. Nothing follows.
    Exit(u32),
}

/// What a shell wrote, on its way to the window.
#[derive(Default)]
struct Output {
    state: Mutex<Flow>,
    changed: Condvar,
}

#[derive(Default)]
struct Flow {
    /// Read from the shell, not sent yet.
    pending: Vec<u8>,
    /// How many bytes were sent that the window has not taken in yet.
    unread: usize,
    /// There is nothing more to read.
    end: bool,
    /// The shell's exit code and when it ended, once it has.
    exit: Option<(u32, Instant)>,
    /// The terminal was closed: nobody is there to send to.
    closed: bool,
}

impl Output {
    fn lock(&self) -> MutexGuard<'_, Flow> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut Flow)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }

    fn wait<'a>(&self, flow: MutexGuard<'a, Flow>) -> MutexGuard<'a, Flow> {
        self.changed.wait(flow).unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the shell until it has nothing more to say, waiting while too much is unsent.
    fn read(&self, mut shell: impl Read) {
        let mut chunk = vec![0; 16 * 1024];
        loop {
            match shell.read(&mut chunk) {
                // On Linux the end is an error: the terminal's other side is closed.
                Ok(0) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
                Ok(n) => {
                    let mut flow = self.lock();
                    while flow.pending.len() >= PENDING_MAX && flow.exit.is_none() && !flow.closed {
                        flow = self.wait(flow);
                    }
                    // Closed, it is still read, so that the shell does not hang on its last words.
                    if !flow.closed {
                        flow.pending.extend_from_slice(&chunk[..n]);
                        self.changed.notify_all();
                    }
                }
            }
        }
        self.change(|flow| flow.end = true);
    }

    /// What to send next, waiting for it; None once the terminal is closed, or its exit was sent.
    fn next(&self) -> Option<Event> {
        let mut flow = self.lock();
        loop {
            if flow.closed {
                return None;
            }
            if !flow.pending.is_empty() {
                if flow.unread < UNREAD_MAX {
                    let chunk = std::mem::take(&mut flow.pending);
                    flow.unread += chunk.len();
                    self.changed.notify_all();
                    return Some(Event::Output(chunk));
                }
            } else if let Some((code, at)) = flow.exit {
                let left = LAST_WORDS.saturating_sub(at.elapsed());
                if flow.end || left.is_zero() {
                    flow.closed = true;
                    self.changed.notify_all();
                    return Some(Event::Exit(code));
                }
                let (waited, _) = self
                    .changed
                    .wait_timeout(flow, left)
                    .unwrap_or_else(|e| e.into_inner());
                flow = waited;
                continue;
            }
            flow = self.wait(flow);
        }
    }

    /// Waits until the shell has ended.
    fn ended(&self) {
        let mut flow = self.lock();
        while flow.exit.is_none() {
            flow = self.wait(flow);
        }
    }
}

/// One open terminal.
struct Terminal {
    /// The label of the window it is in.
    window: String,
    /// What is typed, to the thread that hands it to the shell; gone once that ended.
    input: Option<mpsc::Sender<Vec<u8>>>,
    /// The app's side of the pseudo terminal; gone once the shell ended, which on Windows is
    /// what ends the reading.
    master: Option<Box<dyn MasterPty + Send>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    #[cfg(unix)]
    shell: i32,
    output: Arc<Output>,
}

impl Terminal {
    /// The process group a program started in the shell runs in, while one has the terminal; None
    /// at the prompt. Windows does not tell.
    #[cfg(unix)]
    fn program(&self) -> Option<i32> {
        let foreground = self.master.as_ref()?.process_group_leader()?;
        (foreground != self.shell).then_some(foreground)
    }

    #[cfg(not(unix))]
    fn program(&self) -> Option<i32> {
        None
    }

    /// Ends the shell and what runs in it, as closing a terminal's window does: they are told
    /// that the terminal hung up, and the shell is killed if it goes on regardless.
    fn hang_up(mut self) {
        self.output.change(|flow| {
            flow.closed = true;
            flow.pending = Vec::new();
        });
        #[cfg(unix)]
        if let Some(program) = self.program() {
            // Safety: sends a signal, to a process group the terminal named.
            unsafe { libc::killpg(program, libc::SIGHUP) };
        }
        let _ = self.killer.kill();
        // Off the caller's thread, which is the one that routes input: letting go of the terminal
        // can take Windows a while.
        std::thread::spawn(move || {
            drop(self.master.take());
            #[cfg(unix)]
            {
                std::thread::sleep(GRACE);
                if self.output.lock().exit.is_none() {
                    // Safety: as above; the shell was not waited for yet, so the id is its own.
                    unsafe { libc::kill(self.shell, libc::SIGKILL) };
                }
            }
        });
    }
}

type Open = HashMap<String, Terminal>;

/// The open terminals of every window, by id.
#[derive(Default)]
pub struct Terminals {
    open: Arc<Mutex<Open>>,
    ids: AtomicU64,
}

fn lock(open: &Mutex<Open>) -> MutexGuard<'_, Open> {
    open.lock().unwrap_or_else(|e| e.into_inner())
}

impl Terminals {
    /// Starts `shell` in `folder` on a terminal of `cols` by `rows` in `window`; its id. `tell`
    /// hears what it writes, on a thread of its own, and at last that it ended.
    pub fn open(
        &self,
        window: &str,
        mut shell: CommandBuilder,
        folder: &Path,
        (cols, rows): (u16, u16),
        tell: impl Fn(Event) + Send + 'static,
    ) -> Result<String> {
        let failed = |e: &dyn std::fmt::Display| Error::msg(format!("cannot open a terminal: {e}"));
        shell.cwd(plain(folder));
        let pty = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(|e| failed(&e))?;
        let reader = pty.master.try_clone_reader().map_err(|e| failed(&e))?;
        let mut writer = pty.master.take_writer().map_err(|e| failed(&e))?;
        let mut child = pty.slave.spawn_command(shell).map_err(|e| failed(&e))?;
        // The shell's side is the shell's alone: with the app holding it too, there is no end to read.
        drop(pty.slave);

        let id = self.ids.fetch_add(1, Ordering::Relaxed).to_string();
        let output = Arc::new(Output::default());
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let terminal = Terminal {
            window: window.to_string(),
            input: Some(input),
            master: Some(pty.master),
            killer: child.clone_killer(),
            #[cfg(unix)]
            shell: child.process_id().unwrap_or_default() as i32,
            output: output.clone(),
        };
        lock(&self.open).insert(id.clone(), terminal);

        let flow = output.clone();
        std::thread::spawn(move || flow.read(reader));

        // Typing has a thread of its own too: a program that reads nothing holds up a long paste.
        let flow = output.clone();
        std::thread::spawn(move || {
            for bytes in typed {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
            // Letting go of the writer types Enter and Ctrl+D into the terminal. To a shell still
            // there that would run the command that was being typed as the terminal closed.
            flow.ended();
        });

        let (open, flow, own) = (self.open.clone(), output.clone(), id.clone());
        std::thread::spawn(move || {
            let code = child.wait().map_or(1, |status| status.exit_code());
            flow.change(|flow| flow.exit = Some((code, Instant::now())));
            let (master, input) = match lock(&open).get_mut(&own) {
                Some(terminal) => (terminal.master.take(), terminal.input.take()),
                None => (None, None),
            };
            // Not under the lock: on Windows this waits until the last output was read.
            drop(input);
            drop(master);
        });

        let (open, own) = (self.open.clone(), id.clone());
        std::thread::spawn(move || {
            while let Some(event) = output.next() {
                tell(event);
            }
            lock(&open).remove(&own);
        });
        Ok(id)
    }

    /// Types `text` into the terminal `id` of `window`. Nothing once it ended.
    pub fn write(&self, window: &str, id: &str, text: String) {
        self.with(window, id, |terminal| {
            if let Some(input) = &terminal.input {
                let _ = input.send(text.into_bytes());
            }
        });
    }

    /// Gives the terminal `id` of `window` a new size, which the program in it hears of.
    pub fn resize(&self, window: &str, id: &str, cols: u16, rows: u16) {
        self.with(window, id, |terminal| {
            if let Some(master) = &terminal.master {
                let _ = master.resize(size(cols, rows));
            }
        });
    }

    /// The window has taken in `bytes` more of what the terminal `id` sent it.
    pub fn ack(&self, window: &str, id: &str, bytes: usize) {
        self.with(window, id, |terminal| {
            terminal
                .output
                .change(|flow| flow.unread = flow.unread.saturating_sub(bytes));
        });
    }

    /// The terminals of `window` in which a program runs, which closing them would end; those at
    /// the prompt are not among them. On Windows there is no telling, and none are.
    pub fn busy(&self, window: &str) -> Vec<String> {
        lock(&self.open)
            .iter()
            .filter(|(_, terminal)| terminal.window == window && terminal.program().is_some())
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Ends the terminal `id` of `window`.
    pub fn close(&self, window: &str, id: &str) {
        let closed = {
            let mut open = lock(&self.open);
            match open.get(id) {
                Some(terminal) if terminal.window == window => open.remove(id),
                _ => None,
            }
        };
        if let Some(terminal) = closed {
            terminal.hang_up();
        }
    }

    /// Ends every terminal of `window`.
    pub fn close_all(&self, window: &str) {
        let ids: Vec<String> = lock(&self.open)
            .iter()
            .filter(|(_, terminal)| terminal.window == window)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.close(window, &id);
        }
    }

    /// Runs `f` on the terminal `id`, if it is open and `window`'s.
    fn with(&self, window: &str, id: &str, f: impl FnOnce(&Terminal)) {
        if let Some(terminal) = lock(&self.open).get(id) {
            if terminal.window == window {
                f(terminal);
            }
        }
    }
}

/// A terminal of `cols` by `rows`, at least one of each.
fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(1),
        rows: rows.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// `path` as a shell takes it. On Windows a resolved path starts with `\\?\`, which `cmd` and
/// PowerShell cannot work in.
fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(path) => PathBuf::from(path),
        None => path.to_path_buf(),
    }
}

/// The user's shell, as their terminal starts it.
pub fn user_shell() -> CommandBuilder {
    // With the environment of the login shell, when the app was started from the Dock or a menu.
    crate::env::ready();
    let mut shell = default_shell();
    shell.env("TERM", "xterm-256color");
    shell.env("COLORTERM", "truecolor");
    shell.env("TERM_PROGRAM", "SlopSlides");
    shell.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // An app started from the Dock has no language set; without one, programs take the text for
    // ASCII and print umlauts as escapes. Terminal.app sets it too.
    #[cfg(target_os = "macos")]
    if ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .all(|name| shell.get_env(name).unwrap_or_default().is_empty())
    {
        shell.env("LANG", "en_US.UTF-8");
    }
    shell
}

/// `$SHELL` (or the one of the user's account) as a login shell, as macOS terminals start it.
#[cfg(target_os = "macos")]
fn default_shell() -> CommandBuilder {
    CommandBuilder::new_default_prog()
}

/// `$SHELL`, or the one of the user's account.
#[cfg(all(unix, not(target_os = "macos")))]
fn default_shell() -> CommandBuilder {
    CommandBuilder::new(CommandBuilder::new_default_prog().get_shell())
}

/// PowerShell, the newer one if it is installed; else the command prompt.
#[cfg(windows)]
fn default_shell() -> CommandBuilder {
    let found = ["pwsh.exe", "powershell.exe"]
        .iter()
        .find_map(|name| which::which(name).ok());
    match found {
        Some(path) => {
            let mut shell = CommandBuilder::new(path);
            shell.arg("-NoLogo");
            shell
        }
        None => CommandBuilder::new_default_prog(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// How long a shell gets to do what a test waits for.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// A plain shell, the same on every machine.
    fn shell() -> CommandBuilder {
        #[cfg(unix)]
        {
            let mut shell = CommandBuilder::new("/bin/sh");
            shell.env("PS1", "$ ");
            shell.env("TERM", "dumb");
            shell.env_remove("ENV");
            shell
        }
        #[cfg(windows)]
        CommandBuilder::new("cmd.exe")
    }

    const ENTER: &str = if cfg!(windows) { "\r" } else { "\n" };

    /// A terminal as its window sees it.
    struct Seen<'a> {
        terminals: &'a Terminals,
        id: String,
        events: mpsc::Receiver<Event>,
        text: String,
        ack: bool,
    }

    impl<'a> Seen<'a> {
        fn open(terminals: &'a Terminals, folder: &Path) -> Self {
            let (tell, events) = mpsc::channel();
            let id = terminals
                .open("main", shell(), folder, (80, 24), move |event| {
                    let _ = tell.send(event);
                })
                .unwrap();
            Seen {
                terminals,
                id,
                events,
                text: String::new(),
                ack: true,
            }
        }

        fn enter(&self, line: &str) {
            self.terminals
                .write("main", &self.id, format!("{line}{ENTER}"));
        }

        /// The next event, with what it says added to the text; None when none comes.
        fn next(&mut self, within: Duration) -> Option<Event> {
            let event = self.events.recv_timeout(within).ok()?;
            if let Event::Output(bytes) = &event {
                let text = String::from_utf8_lossy(bytes).into_owned();
                // Windows asks where the cursor is before it goes on, as xterm.js answers.
                if text.contains("\x1b[6n") {
                    self.terminals.write("main", &self.id, "\x1b[1;1R".into());
                }
                self.text += &text;
                if self.ack {
                    self.terminals.ack("main", &self.id, bytes.len());
                }
            }
            Some(event)
        }

        /// Waits until `needle` was written.
        fn until(&mut self, needle: &str) {
            let start = Instant::now();
            while !self.text.contains(needle) {
                assert!(start.elapsed() < PATIENCE, "no {needle:?} in {}", self.text);
                self.next(Duration::from_millis(100));
            }
        }

        /// Waits until the shell ended; its exit code.
        fn exit(&mut self) -> u32 {
            let start = Instant::now();
            loop {
                if let Some(Event::Exit(code)) = self.next(Duration::from_millis(100)) {
                    return code;
                }
                assert!(start.elapsed() < PATIENCE, "still there: {}", self.text);
            }
        }
    }

    fn eventually(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < PATIENCE, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_shell_runs_commands_in_its_folder_and_says_how_it_ended() {
        let dir = TempDir::canonical("terminal");
        dir.write("quarterly.txt", "");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.enter(if cfg!(windows) { "dir /b" } else { "ls" });
        seen.until("quarterly.txt");
        seen.enter("exit 7");
        assert_eq!(seen.exit(), 7);
        eventually("the ended terminal is gone", || {
            lock(&terminals.open).is_empty()
        });
        // What comes late for it is dropped.
        terminals.write("main", &seen.id, "ls\n".into());
        terminals.resize("main", &seen.id, 10, 10);
        terminals.close("main", &seen.id);
    }

    #[test]
    fn terminals_run_side_by_side_each_with_what_is_typed_into_it() {
        let (one, two) = (
            TempDir::canonical("terminal"),
            TempDir::canonical("terminal"),
        );
        let terminals = Terminals::default();
        let mut first = Seen::open(&terminals, &one);
        let mut second = Seen::open(&terminals, &two);
        assert_ne!(first.id, second.id);
        // The first is at work, and stays so, while the second answers.
        first.enter(if cfg!(windows) {
            "ping -n 60 127.0.0.1"
        } else {
            "echo at-$((40 + 2)); sleep 60"
        });
        first.until(if cfg!(windows) { "127.0.0.1" } else { "at-42" });
        second.enter("echo second");
        second.until("second");
        second.enter("exit 0");
        assert_eq!(second.exit(), 0);
        assert!(!first.text.contains("second"));
        assert!(lock(&terminals.open).contains_key(&first.id));
        terminals.close("main", &first.id);
    }

    #[test]
    fn a_window_reaches_only_its_own_terminals_and_closing_it_ends_all_of_them() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mine = Seen::open(&terminals, &dir);
        let also_mine = Seen::open(&terminals, &dir);
        let other = terminals
            .open("window-2", shell(), &dir, (80, 24), |_| {})
            .unwrap();
        terminals.close("window-2", &mine.id);
        assert_eq!(lock(&terminals.open).len(), 3);
        let ends: Vec<_> = [&mine.id, &also_mine.id]
            .map(|id| lock(&terminals.open)[id].output.clone())
            .into();
        terminals.close_all("main");
        assert_eq!(
            lock(&terminals.open).keys().collect::<Vec<_>>(),
            [&other],
            "the other window's stays"
        );
        for output in ends {
            eventually("the shell ended", || output.lock().exit.is_some());
        }
        terminals.close_all("window-2");
    }

    #[test]
    fn output_waits_for_a_window_that_is_behind_and_comes_whole_once_it_caught_up() {
        // Without a shell, whose writing speed would decide what this sees.
        let written: Vec<u8> = (0..4 * UNREAD_MAX).map(|i| (i % 251) as u8).collect();
        let output = Arc::new(Output::default());
        let (flow, source) = (output.clone(), written.clone());
        let reading = std::thread::spawn(move || flow.read(&source[..]));
        let mut got = Vec::new();
        while got.len() < UNREAD_MAX {
            let Some(Event::Output(chunk)) = output.next() else {
                panic!("no output");
            };
            got.extend(chunk);
        }
        // Nothing was taken in: what is unsent fills up and the shell is read no further.
        eventually("the reading stops", || {
            output.lock().pending.len() >= PENDING_MAX
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(output.lock().unread >= UNREAD_MAX);
        assert!(!reading.is_finished());
        // It caught up, and keeps up from here on.
        output.change(|flow| flow.unread = 0);
        while got.len() < written.len() {
            let Some(Event::Output(chunk)) = output.next() else {
                panic!("no output");
            };
            output.change(|flow| flow.unread -= chunk.len());
            got.extend(chunk);
        }
        reading.join().unwrap();
        assert!(got == written, "in order, with nothing lost");
        output.change(|flow| flow.exit = Some((3, Instant::now())));
        assert_eq!(output.next(), Some(Event::Exit(3)));
        assert_eq!(output.next(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_hears_of_the_terminals_size() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.enter("stty size");
        seen.until("24 80");
        terminals.resize("main", &seen.id, 101, 33);
        seen.enter("stty size");
        seen.until("33 101");
        // Folded away the panel has no size; the terminal keeps at least a cell.
        terminals.resize("main", &seen.id, 0, 0);
        seen.enter("stty size");
        seen.until("1 1");
        terminals.close("main", &seen.id);
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_is_busy_while_a_program_runs_in_it() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.until("$ ");
        assert!(terminals.busy("main").is_empty(), "at the prompt");
        seen.enter("sleep 60");
        eventually("busy", || terminals.busy("main") == [seen.id.clone()]);
        assert!(terminals.busy("window-2").is_empty());
        // Ctrl+C
        terminals.write("main", &seen.id, "\x03".into());
        eventually("back at the prompt", || terminals.busy("main").is_empty());
        terminals.close("main", &seen.id);
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_terminal_ends_the_program_in_it() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.enter("sh -c 'echo $$ > pid; exec sleep 60'");
        eventually("the program started", || {
            std::fs::read_to_string(dir.join("pid")).is_ok_and(|pid| pid.ends_with('\n'))
        });
        let pid: i32 = std::fs::read_to_string(dir.join("pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // Safety: signal 0 only asks whether the process is there.
        let alive = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive());
        terminals.close("main", &seen.id);
        eventually("the program ended", || !alive());
        while let Some(event) = seen.next(Duration::from_millis(100)) {
            assert!(
                matches!(event, Event::Output(_)),
                "a closed tab hears no exit"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_terminal_does_not_run_the_command_being_typed() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.until("$ ");
        // Typed, without Enter, in a shell that does not go when it is hung up on.
        seen.enter("trap '' HUP");
        terminals.write("main", &seen.id, "touch not-asked-for".into());
        seen.until("touch not-asked-for");
        let output = lock(&terminals.open)[&seen.id].output.clone();
        terminals.close("main", &seen.id);
        eventually("it is killed in the end", || output.lock().exit.is_some());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!dir.join("not-asked-for").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_that_leaves_a_program_behind_still_ends_its_terminal() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let mut seen = Seen::open(&terminals, &dir);
        seen.enter("(trap '' HUP; sleep 8) & exit 0");
        let start = Instant::now();
        assert_eq!(seen.exit(), 0);
        assert!(start.elapsed() < Duration::from_secs(6));
    }

    #[test]
    fn a_folder_that_is_gone_or_a_shell_that_is_not_there_says_so() {
        let dir = TempDir::canonical("terminal");
        let terminals = Terminals::default();
        let missing = CommandBuilder::new(dir.join("no-such-shell"));
        let error = terminals
            .open("main", missing, &dir, (80, 24), |_| {})
            .unwrap_err();
        assert!(error.to_string().starts_with("cannot open a terminal: "));
        assert!(lock(&terminals.open).is_empty());
    }

    #[test]
    fn the_users_shell_knows_what_terminal_it_is_in() {
        let shell = user_shell();
        assert_eq!(shell.get_env("TERM").unwrap(), "xterm-256color");
        assert_eq!(shell.get_env("COLORTERM").unwrap(), "truecolor");
        assert_eq!(shell.get_env("TERM_PROGRAM").unwrap(), "SlopSlides");
        #[cfg(target_os = "macos")]
        assert!(["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .any(|name| shell.get_env(name).is_some_and(|value| !value.is_empty())));
    }

    #[test]
    fn a_shell_gets_its_folder_without_the_windows_prefix() {
        assert_eq!(
            plain(Path::new(r"\\?\C:\my talks")),
            Path::new(r"C:\my talks")
        );
        assert_eq!(
            plain(Path::new(r"\\?\UNC\server\talks")),
            Path::new(r"\\server\talks")
        );
        assert_eq!(plain(Path::new("/my talks")), Path::new("/my talks"));
    }
}
