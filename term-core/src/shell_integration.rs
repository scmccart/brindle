//! Shell integration: OSC 133 semantic prompt marks, and VS Code's OSC 633.
//!
//! Shells that load one of the scripts in `shell-integration/` emit
//! `ESC ]133;A` (prompt start), `B` (command start), `C` (output start) and
//! `D;<exit>` (command finished). vte drops unknown OSCs, so [`Parser`]
//! scans the byte stream itself, splits it at each mark, and records the
//! mark at the cursor position the output before it produced.
//!
//! VS Code's shell integration (OSC 633) is a superset: its `A`–`D` are the
//! same marks, `633;E;<line>[;<nonce>]` reports the command line as typed
//! (with `\\` and `\xHH` escapes, [`decode_vscode`]), and `633;P;Cwd=<path>`
//! reports the working directory. Its other kinds are ignored, and so is
//! the nonce: a reported line is only ever copied, never run. fish 4, which
//! writes its own OSC 133 marks, reports the line on its `C` instead
//! (`133;C;cmdline_url=<percent-encoded line>`), which counts the same.
//!
//! Marks are stored as absolute line numbers (`base + Line`). `base` counts
//! every line that scrolled off the top of the live screen. It is kept up
//! to date by noting which row sat at `Line(0)` before each processor call
//! and finding it again afterwards (alacritty rotates rows, it never copies
//! their cells), which still works when the history is full and recycling
//! rows. Resizes remap marks through logical (unwrapped) lines; see
//! `openspec/changes/archive/2026-10-08-add-shell-integration/design.md`.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use parking_lot::Mutex;

/// One OSC 133 (or OSC 633) mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    PromptStart,
    CommandStart,
    OutputStart,
    /// Command finished, with its exit status when the shell gave one.
    CommandEnd(Option<i32>),
}

/// A point in the stream where the parser must stop and look at the term.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Split {
    /// After the OSC terminator.
    Mark(Mark),
    /// Before the final byte of `CSI ? 1049|1047|47 h/l`.
    AltScreen,
    /// Before the final byte of `CSI 3 J`.
    ClearHistory,
    /// Before the final byte of `CSI J` / `CSI 0 J` (cursor to end of
    /// screen) or, with `above`, `CSI 1 J` (start of screen to cursor).
    /// These erase in place without scrolling; tmux's `clear` is
    /// `CSI H CSI J`, unlike xterm's scrolling `CSI 2 J`.
    Erase { above: bool },
    /// After `ESC c`.
    Reset,
    /// After an OSC 7, OSC 9;9 or OSC 633 `P;Cwd` working-directory report,
    /// which the scanner holds in `cwd`.
    Cwd,
    /// After an OSC 633 `E` command line, which the scanner holds in `line`.
    CommandLine,
}

impl Split {
    /// Whether the stream is split before the byte that completed the
    /// sequence (which is then fed on its own) rather than after it.
    fn before(self) -> bool {
        matches!(
            self,
            Split::AltScreen | Split::ClearHistory | Split::Erase { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    Csi,
    Osc,
    /// DCS, SOS, PM or APC: ignored until ESC.
    String,
}

/// How a terminal's directory reports (OSC 7, 9;9) spell paths: the
/// platform its program runs on, which the caller knows and this crate doesn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    /// `/home/u`: Linux and other Unix programs.
    Posix,
    /// `C:\src`, on a drive letter; OSC 7's `/C:/src` means `C:\src`.
    Windows,
}

/// Whether `path` is a plain absolute path of the platform, in `style`:
/// the one rule for a path that came from a program, which says what a
/// directory report may name, what a record of one may keep and what a
/// `file:` link may show.
/// - **POSIX:** it starts with `/`.
/// - **Windows:** it is on a drive letter, `X:\` or `X:/`, and what
///   follows the drive has no `:`, no `"` and no control character.
///
/// So on Windows a UNC path (`\\host\share`), a device or extended path
/// (`\\.\…`, `\\?\…`, `\??\…`, `\Device\…`), a path with no drive or none
/// from its root (`\src`, `C:src`) and a stream of a file (`C:\a.txt:s`)
/// are not. Such a path is one Brindle later looks at, starts a program
/// in or hands to the shell, and only a drive names a place the user set
/// up; no file's name holds one of those characters, and each means
/// something to what reads the path next.
pub fn is_absolute_path(path: &str, style: PathStyle) -> bool {
    match style {
        PathStyle::Posix => path.starts_with('/'),
        PathStyle::Windows => match path.as_bytes() {
            // The drive and its separator are ASCII, so `3` is a boundary.
            [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic() => {
                path.get(3..).is_some_and(|rest| {
                    !rest
                        .chars()
                        .any(|c| matches!(c, ':' | '"') || c.is_control())
                })
            }
            _ => false,
        },
    }
}

// Enough for a working-directory report's percent-encoded path.
const OSC_KEEP: usize = 4096;
const CSI_KEEP: usize = 32;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// A byte-level state machine that follows vte's closely enough to find
/// OSC 133 marks and the few other sequences that move marks around. Its
/// state carries across calls, so sequences may be split between reads.
#[derive(Debug)]
pub struct Scanner {
    state: State,
    buf: Vec<u8>,
    overflow: bool,
    intermediate: bool,
    /// How working-directory reports spell paths.
    style: PathStyle,
    /// The directory the last [`Split::Cwd`] reported.
    cwd: Option<PathBuf>,
    /// The command line the last [`Split::CommandLine`] reported.
    line: Option<String>,
}

impl Scanner {
    fn new(style: PathStyle) -> Self {
        Self {
            state: State::default(),
            buf: Vec::new(),
            overflow: false,
            intermediate: false,
            style,
            cwd: None,
            line: None,
        }
    }

    /// Scans `bytes` up to the first split point. Returns the index of the
    /// byte that completed it and what was found, or `None` when the whole
    /// slice was consumed without one.
    fn scan(&mut self, bytes: &[u8]) -> Option<(usize, Split)> {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == State::Ground {
                // Fast path: nothing interesting happens until an ESC.
                i += bytes[i..].iter().position(|&b| b == ESC)?;
            }
            if let Some(split) = self.byte(bytes[i]) {
                return Some((i, split));
            }
            i += 1;
        }
        None
    }

    fn reset_buf(&mut self) {
        self.buf.clear();
        self.overflow = false;
        self.intermediate = false;
    }

    fn keep(&mut self, b: u8, limit: usize) {
        if self.buf.len() < limit {
            self.buf.push(b);
        } else {
            self.overflow = true;
        }
    }

    fn byte(&mut self, b: u8) -> Option<Split> {
        if b == CAN || b == SUB {
            self.state = State::Ground;
            return None;
        }
        match self.state {
            State::Ground => {
                if b == ESC {
                    self.state = State::Escape;
                }
                None
            }
            State::Escape => {
                self.state = match b {
                    ESC => State::Escape,
                    b'[' => {
                        self.reset_buf();
                        State::Csi
                    }
                    b']' => {
                        self.reset_buf();
                        State::Osc
                    }
                    b'P' | b'X' | b'^' | b'_' => State::String,
                    b'c' => {
                        self.state = State::Ground;
                        return Some(Split::Reset);
                    }
                    0x20..=0x2f => State::EscapeIntermediate,
                    // C0 controls are executed without leaving the sequence.
                    0x00..=0x1f => State::Escape,
                    _ => State::Ground,
                };
                None
            }
            State::EscapeIntermediate => {
                self.state = match b {
                    ESC => State::Escape,
                    0x00..=0x2f => State::EscapeIntermediate,
                    _ => State::Ground,
                };
                None
            }
            State::Csi => match b {
                ESC => {
                    self.state = State::Escape;
                    None
                }
                0x30..=0x3f => {
                    self.keep(b, CSI_KEEP);
                    None
                }
                0x20..=0x2f => {
                    self.intermediate = true;
                    None
                }
                0x40..=0x7e => {
                    self.state = State::Ground;
                    self.csi_split(b)
                }
                _ => None,
            },
            State::Osc => match b {
                BEL => {
                    self.state = State::Ground;
                    self.osc_split()
                }
                // vte dispatches the OSC when ESC arrives; the `\` of ST is
                // then an ordinary escape sequence.
                ESC => {
                    self.state = State::Escape;
                    self.osc_split()
                }
                0x00..=0x1f => None,
                _ => {
                    self.keep(b, OSC_KEEP);
                    None
                }
            },
            State::String => {
                if b == ESC {
                    self.state = State::Escape;
                }
                None
            }
        }
    }

    fn csi_split(&self, final_byte: u8) -> Option<Split> {
        if self.intermediate || self.overflow {
            return None;
        }
        match final_byte {
            b'J' => match self.buf.as_slice() {
                b"3" => Some(Split::ClearHistory),
                b"" | b"0" => Some(Split::Erase { above: false }),
                b"1" => Some(Split::Erase { above: true }),
                _ => None,
            },
            b'h' | b'l' => {
                let params = self.buf.strip_prefix(b"?")?;
                params
                    .split(|&b| b == b';')
                    .any(|p| matches!(p, b"1049" | b"1047" | b"47"))
                    .then_some(Split::AltScreen)
            }
            _ => None,
        }
    }

    fn osc_split(&mut self) -> Option<Split> {
        if let Some(mark) = parse_mark(&self.buf) {
            // fish 4 writes its own `C` with the line, before the script's
            // `E` (sent from `fish_preexec`, which runs after it) could.
            self.line = (mark == Mark::OutputStart && !self.overflow)
                .then(|| output_mark_line(&self.buf))
                .flatten();
            return Some(Split::Mark(mark));
        }
        // A cut-off path would name the wrong directory, and a cut-off line
        // the wrong command.
        if self.overflow {
            return None;
        }
        if let Some(line) = parse_command_line(&self.buf) {
            self.line = Some(line);
            return Some(Split::CommandLine);
        }
        let dir = reported_dir(&self.buf, self.style)?;
        self.cwd = Some(PathBuf::from(dir));
        Some(Split::Cwd)
    }
}

/// The directory an OSC body reports, if it is a plain absolute path in
/// `style` ([`is_absolute_path`]): OSC 7's
/// `7;file://<host>/<percent-encoded path>`, ConEmu's `9;9;<path>`, the
/// path optionally in double quotes, or VS Code's `633;P;Cwd=<path>`, its
/// escapes decoded ([`decode_vscode`]). A `Cwd` value with a raw `;` is
/// refused: VS Code ends the value there, and a cut-off path would name the
/// wrong directory.
///
/// In the Windows style OSC 7's `/C:/src` means `C:\src`, and its path is a
/// directory only in that form, a slash before a drive letter. Any other
/// is refused as it was written, before a `/` becomes a `\`: `//host/share`
/// would otherwise turn into `\\host\share`.
fn reported_dir(body: &[u8], style: PathStyle) -> Option<String> {
    let body = std::str::from_utf8(body).ok()?;
    let path = if let Some(uri) = body.strip_prefix("7;") {
        let rest = uri.strip_prefix("file://")?;
        let path = percent_decode(&rest[rest.find('/')?..])?;
        match style {
            PathStyle::Posix => path,
            PathStyle::Windows => {
                // `/C:/x`: without the slash before the drive letter.
                let drive_path = path
                    .strip_prefix('/')
                    .filter(|rest| is_absolute_path(rest, style))?;
                drive_path.replace('/', "\\")
            }
        }
    } else if let Some(value) = body.strip_prefix("633;P;Cwd=") {
        if value.contains(';') {
            return None;
        }
        decode_vscode(value.as_bytes())?
    } else {
        let path = body.strip_prefix("9;9;")?.trim();
        path.strip_prefix('"')
            .and_then(|p| p.strip_suffix('"'))
            .unwrap_or(path)
            .to_string()
    };
    is_absolute_path(&path, style).then_some(path)
}

/// VS Code's OSC 633 escapes decoded, as UTF-8: `\\` is `\` and `\xHH` the
/// byte `HH` (either case). A backslash before anything else stays itself,
/// as VS Code leaves it. `None` when the result isn't UTF-8.
pub fn decode_vscode(text: &[u8]) -> Option<String> {
    fn nibble(d: u8) -> Option<u8> {
        match d {
            b'0'..=b'9' => Some(d - b'0'),
            b'a'..=b'f' => Some(d - b'a' + 10),
            b'A'..=b'F' => Some(d - b'A' + 10),
            _ => None,
        }
    }
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&b, tail)) = rest.split_first() {
        let escape = match (b, tail) {
            (b'\\', [b'\\', after @ ..]) => Some((b'\\', after)),
            (b'\\', [b'x', high, low, after @ ..]) => nibble(*high)
                .zip(nibble(*low))
                .map(|(high, low)| (high << 4 | low, after)),
            _ => None,
        };
        let (byte, after) = escape.unwrap_or((b, tail));
        bytes.push(byte);
        rest = after;
    }
    String::from_utf8(bytes).ok()
}

/// `line` in VS Code's OSC 633 escapes, as [`decode_vscode`] reads them:
/// `\` as `\\`, and `;` and control characters as `\xHH` (a character
/// above U+007F is a control only in C1, which it writes as its UTF-8
/// bytes). The replay writes reported lines with it.
pub fn encode_vscode(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut utf8 = [0; 4];
    for c in line.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\x3b"),
            c if c.is_control() => {
                for b in c.encode_utf8(&mut utf8).bytes() {
                    let _ = write!(out, "\\x{b:02x}");
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// The command line an OSC body reports, VS Code's
/// `633;E;<line>[;<nonce>]`: the line up to the first raw `;` (the nonce
/// after it is ignored), its escapes decoded. `None` for an empty line, one
/// that isn't UTF-8, or one with a control character other than a newline.
fn parse_command_line(body: &[u8]) -> Option<String> {
    let rest = body.strip_prefix(b"633;E;")?;
    let escaped = rest.split(|&b| b == b';').next().unwrap_or_default();
    clean_line(decode_vscode(escaped)?)
}

/// The command line an output mark carries, as fish 4 sends it with the
/// marks it writes itself: `133;C;cmdline_url=<percent-encoded line>`
/// (or `633;C;…`), among the mark's other `;` parameters. `None` for a mark
/// without one, or a line [`parse_command_line`] would refuse.
fn output_mark_line(body: &[u8]) -> Option<String> {
    let rest = body
        .strip_prefix(b"133;C;")
        .or_else(|| body.strip_prefix(b"633;C;"))?;
    let encoded = rest
        .split(|&b| b == b';')
        .find_map(|param| param.strip_prefix(b"cmdline_url="))?;
    clean_line(percent_decode(std::str::from_utf8(encoded).ok()?)?)
}

/// `line`, if it is one a command can have: not empty, and with no control
/// character other than a newline.
fn clean_line(line: String) -> Option<String> {
    let clean = !line.is_empty() && !line.chars().any(|c| c.is_control() && c != '\n');
    clean.then_some(line)
}

/// `%XX` escapes decoded, as UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(b);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

/// Parses the body of an OSC (`133;D;1`, or VS Code's `633;D;1`) into a
/// mark. 633's other kinds (`E`, `F`, `G`, `H`, `P`) are no mark.
fn parse_mark(body: &[u8]) -> Option<Mark> {
    let mut fields = body.split(|&b| b == b';');
    if !matches!(fields.next()?, b"133" | b"633") {
        return None;
    }
    let mark = match fields.next()? {
        b"A" => Mark::PromptStart,
        b"B" => Mark::CommandStart,
        b"C" => Mark::OutputStart,
        b"D" => Mark::CommandEnd(
            fields
                .next()
                .and_then(|f| std::str::from_utf8(f).ok())
                .and_then(|s| s.trim().parse().ok()),
        ),
        _ => return None,
    };
    Some(mark)
}

// ---- marks ------------------------------------------------------------------

/// A position as an absolute line (see the module docs) and a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: i64,
    pub col: usize,
}

/// One prompt and, once the user runs something, its command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub prompt: Pos,
    pub input: Option<Pos>,
    pub output: Option<Pos>,
    pub end: Option<Pos>,
    pub exit: Option<i32>,
    /// The command line the shell reported (OSC 633 `E`, or the
    /// `cmdline_url` of its `C` mark) before its output started: at most
    /// [`OSC_KEEP`] bytes, with no control character but newlines. Only ever
    /// copied, never run.
    pub line: Option<String>,
}

impl Command {
    fn new(prompt: Pos) -> Self {
        Self {
            prompt,
            input: None,
            output: None,
            end: None,
            exit: None,
            line: None,
        }
    }

    /// The last line any of its marks is on.
    fn last_line(&self) -> i64 {
        [Some(self.prompt), self.input, self.output, self.end]
            .into_iter()
            .flatten()
            .map(|p| p.line)
            .max()
            .unwrap_or(0)
    }

    pub fn failed(&self) -> bool {
        self.exit.is_some_and(|e| e != 0)
    }

    fn positions_mut(&mut self) -> [Option<&mut Pos>; 4] {
        [
            Some(&mut self.prompt),
            self.input.as_mut(),
            self.output.as_mut(),
            self.end.as_mut(),
        ]
    }
}

/// Most commands kept per terminal.
const MAX_COMMANDS: usize = 10_000;

/// A row's identity: the address of its cells. Only compared, never read.
type RowId = *const Cell;

fn row_id<T>(term: &Term<T>, line: i32) -> RowId {
    &term.grid()[Line(line)][Column(0)] as *const Cell
}

/// Where things were before a processor call.
struct Probe {
    alt: bool,
    top: RowId,
    cursor_line: i32,
    cursor: RowId,
}

impl Probe {
    fn new<T>(term: &Term<T>) -> Self {
        let cursor_line = term.grid().cursor.point.line.0;
        Probe {
            alt: term.mode().contains(TermMode::ALT_SCREEN),
            top: row_id(term, 0),
            cursor_line,
            cursor: row_id(term, cursor_line),
        }
    }
}

/// A mark's place in the text, independent of line wrapping: how many
/// logical lines above the cursor's it is, and its cell offset within it.
#[derive(Debug, Clone, Copy)]
struct Logical {
    above: i64,
    offset: usize,
}

/// Logical line index and row-within-logical-line for every grid line,
/// from the top of the history down.
struct LogicalMap {
    top: i32,
    rows: Vec<(i64, usize)>,
    /// First grid line of each logical line.
    starts: Vec<i32>,
    cols: usize,
}

impl LogicalMap {
    fn new<T>(term: &Term<T>) -> Self {
        let grid = term.grid();
        let top = grid.topmost_line().0;
        let bottom = grid.bottommost_line().0;
        let cols = grid.columns();
        let mut rows = Vec::with_capacity((bottom - top + 1) as usize);
        let mut starts = Vec::new();
        let mut wrapped = false;
        let mut index = -1i64;
        let mut row_in = 0;
        for line in top..=bottom {
            if wrapped {
                row_in += 1;
            } else {
                index += 1;
                row_in = 0;
                starts.push(line);
            }
            rows.push((index, row_in));
            wrapped = grid[Line(line)][Column(cols - 1)]
                .flags
                .contains(Flags::WRAPLINE);
        }
        LogicalMap {
            top,
            rows,
            starts,
            cols,
        }
    }

    fn get(&self, line: i32) -> Option<(i64, usize)> {
        let i = usize::try_from(line - self.top).ok()?;
        self.rows.get(i).copied()
    }
}

/// The marks recorded for one terminal.
#[derive(Debug, Default)]
pub struct Marks {
    commands: VecDeque<Command>,
    /// Lines scrolled off the top of the live screen so far.
    base: i64,
    /// Logical positions taken on entering the alternate screen, restored
    /// on leaving it if the window was resized meanwhile.
    alt_snapshot: Option<Vec<Option<Logical>>>,
    alt_resized: bool,
    /// Absolute line of the top of the history, as of the last prune.
    top: i64,
    /// The working directory the program last reported (OSC 7, 9;9 or 633
    /// `P;Cwd`). A reset keeps it: the shell is still there.
    reported_dir: Option<PathBuf>,
    /// Whether a prompt mark (`A`) has ever been recorded: the program
    /// runs a shell-integration script. Sticky: a reset, a clear or a
    /// prune keeps it.
    prompt_seen: bool,
}

impl Marks {
    /// Whether the program has sent a prompt mark (OSC 133 or 633 `A`),
    /// which is what tells a shell with integration from one without.
    pub fn prompt_seen(&self) -> bool {
        self.prompt_seen
    }

    /// The commands recorded, oldest first.
    pub fn commands(&self) -> &VecDeque<Command> {
        &self.commands
    }

    /// A position's grid line (`Line` value; negative is history).
    pub fn line(&self, pos: Pos) -> i64 {
        pos.line - self.base
    }

    fn pos<T>(&self, term: &Term<T>) -> Pos {
        let p = term.grid().cursor.point;
        Pos {
            line: self.base + p.line.0 as i64,
            col: p.column.0,
        }
    }

    pub fn clear(&mut self) {
        self.commands.clear();
        self.alt_snapshot = None;
    }

    /// The working directory the program last reported (OSC 7, 9;9 or 633 `P;Cwd`).
    pub fn reported_dir(&self) -> Option<&Path> {
        self.reported_dir.as_deref()
    }

    /// Records `mark` at the cursor.
    pub fn record<T>(&mut self, term: &Term<T>, mark: Mark) {
        if mark == Mark::PromptStart {
            self.prompt_seen = true;
        }
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let pos = self.pos(term);
        let last = self.commands.back_mut();
        match mark {
            Mark::PromptStart => match last {
                // The same prompt drawn again (a redraw, or a second
                // integration emitting its own marks).
                Some(c) if c.output.is_none() && c.prompt.line == pos.line => {
                    c.prompt = pos;
                    c.input = None;
                    c.line = None;
                }
                _ => self.push(Command::new(pos)),
            },
            Mark::CommandStart => match last {
                Some(c) if c.output.is_none() => c.input = Some(pos),
                _ => self.push(Command {
                    input: Some(pos),
                    ..Command::new(pos)
                }),
            },
            Mark::OutputStart => {
                if let Some(c) = last
                    && c.output.is_none()
                    && c.end.is_none()
                {
                    c.output = Some(pos);
                }
            }
            Mark::CommandEnd(exit) => {
                if let Some(c) = last
                    && c.output.is_some()
                    && c.end.is_none()
                {
                    c.end = Some(pos);
                    c.exit = exit;
                }
            }
        }
    }

    /// Sets the latest command's reported line (OSC 633 `E`), unless its
    /// output has started: a line reported after `C` belongs to no command
    /// it can be told apart from, so it is ignored.
    pub fn set_line(&mut self, line: String) {
        if let Some(c) = self.commands.back_mut()
            && c.output.is_none()
        {
            c.line = Some(line);
        }
    }

    fn push(&mut self, command: Command) {
        if self.commands.len() >= MAX_COMMANDS {
            self.commands.pop_front();
        }
        self.commands.push_back(command);
    }

    /// Accounts for whatever a processor call did to the primary grid.
    fn track<T>(&mut self, term: &Term<T>, probe: Probe) {
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        if probe.alt || alt {
            // The primary grid doesn't scroll while it's hidden.
            if probe.alt && !alt {
                let snapshot = self.alt_snapshot.take();
                if std::mem::take(&mut self.alt_resized)
                    && let Some(snapshot) = snapshot
                {
                    self.restore(term, &snapshot);
                }
            }
            return;
        }
        let grid = term.grid();
        let top = grid.topmost_line().0;
        let bottom = grid.bottommost_line().0;
        let find = |id: RowId, mut lines: Box<dyn Iterator<Item = i32>>| {
            lines.find(|&l| row_id(term, l) == id)
        };
        let moved_up = if let Some(line) = find(probe.top, Box::new((top..=0).rev())) {
            Some(-(line as i64))
        } else if let Some(line) = find(
            probe.cursor,
            Box::new((top..=probe.cursor_line.min(bottom)).rev()),
        ) {
            Some((probe.cursor_line - line) as i64)
        } else {
            find(probe.top, Box::new(1..=bottom)).map(|line| -(line as i64))
        };
        match moved_up {
            Some(lines) => {
                self.base += lines;
                self.prune(term);
            }
            // Everything that was on screen has gone (more than the whole
            // history scrolled, or it was cleared): so have all marks.
            None => self.clear(),
        }
    }

    /// Forgets commands whose prompt is about to be erased in place by
    /// `CSI J` (below the cursor) or `CSI 1 J` (above it). Only the prompt
    /// decides: shells erase below the cursor right after drawing their
    /// prompt, which must keep the current prompt (it starts before the
    /// cursor), and a late `D` for a dropped command is ignored anyway.
    pub fn erase<T>(&mut self, term: &Term<T>, above: bool) {
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let cursor = self.pos(term);
        let erased = |p: Pos| {
            if above {
                p.line < cursor.line || (p.line == cursor.line && p.col <= cursor.col)
            } else {
                p.line > cursor.line || (p.line == cursor.line && p.col >= cursor.col)
            }
        };
        self.commands.retain(|c| !erased(c.prompt));
    }

    /// Drops commands whose lines are no longer in the grid.
    pub fn prune<T>(&mut self, term: &Term<T>) {
        let grid = term.grid();
        let top = self.base + grid.topmost_line().0 as i64;
        let bottom = self.base + grid.bottommost_line().0 as i64;
        self.top = top;
        while self.commands.front().is_some_and(|c| c.last_line() < top) {
            self.commands.pop_front();
        }
        while self.commands.back().is_some_and(|c| c.prompt.line > bottom) {
            self.commands.pop_back();
        }
    }

    fn snapshot<T>(&self, term: &Term<T>) -> Vec<Option<Logical>> {
        if self.commands.is_empty() {
            return Vec::new();
        }
        let map = LogicalMap::new(term);
        let Some((cursor_index, _)) = map.get(term.grid().cursor.point.line.0) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(self.commands.len() * 4);
        for c in &self.commands {
            for pos in [Some(c.prompt), c.input, c.output, c.end] {
                out.push(pos.and_then(|pos| {
                    let (index, row_in) = map.get(self.line(pos) as i32)?;
                    Some(Logical {
                        above: cursor_index - index,
                        offset: row_in * map.cols + pos.col,
                    })
                }));
            }
        }
        out
    }

    fn restore<T>(&mut self, term: &Term<T>, snapshot: &[Option<Logical>]) {
        if snapshot.len() != self.commands.len() * 4 {
            self.clear();
            return;
        }
        let map = LogicalMap::new(term);
        let Some((cursor_index, _)) = map.get(term.grid().cursor.point.line.0) else {
            self.clear();
            return;
        };
        let base = self.base;
        let place = |logical: Logical| -> Option<Pos> {
            let index = usize::try_from(cursor_index - logical.above).ok()?;
            let start = *map.starts.get(index)?;
            let end = map
                .starts
                .get(index + 1)
                .map(|s| s - 1)
                .unwrap_or(map.top + map.rows.len() as i32 - 1);
            let line = (start + (logical.offset / map.cols) as i32).min(end);
            Some(Pos {
                line: base + line as i64,
                col: (logical.offset % map.cols).min(map.cols - 1),
            })
        };
        let mut kept = VecDeque::with_capacity(self.commands.len());
        for (mut c, chunk) in self.commands.drain(..).zip(snapshot.chunks(4)) {
            let Some(prompt) = chunk[0].and_then(place) else {
                continue;
            };
            c.prompt = prompt;
            let mut lost = false;
            for (slot, logical) in c.positions_mut().into_iter().zip(chunk).skip(1) {
                if let Some(slot) = slot {
                    match logical.and_then(place) {
                        Some(pos) => *slot = pos,
                        None => lost = true,
                    }
                }
            }
            if !lost {
                kept.push_back(c);
            }
        }
        self.commands = kept;
        self.prune(term);
    }

    /// Resizes `term`, carrying the marks along with the reflowed text.
    pub fn resize<T, S: Dimensions>(&mut self, term: &mut Term<T>, size: S) {
        if term.mode().contains(TermMode::ALT_SCREEN) {
            term.resize(size);
            self.alt_resized = true;
            return;
        }
        let snapshot = self.snapshot(term);
        term.resize(size);
        if !self.commands.is_empty() {
            self.restore(term, &snapshot);
        }
    }

    // ---- queries ----------------------------------------------------------------

    /// Grid lines of prompts still in the grid, oldest first.
    pub fn prompt_lines(&self) -> impl DoubleEndedIterator<Item = i64> + '_ {
        self.commands
            .iter()
            .filter(|c| c.prompt.line >= self.top)
            .map(|c| self.line(c.prompt))
    }

    /// The prompt line to bring to the top of the view when jumping from a
    /// view whose top line is `top`.
    pub fn jump_target(&self, top: i64, previous: bool) -> Option<i64> {
        if previous {
            self.prompt_lines().rev().find(|&l| l < top)
        } else {
            self.prompt_lines().find(|&l| l > top)
        }
    }

    /// Grid points spanning the most recent command output, inclusive, or
    /// `None` when there is none or it is empty.
    pub fn last_output<T>(&self, term: &Term<T>) -> Option<(Point, Point)> {
        let index = self.commands.iter().rposition(|c| c.output.is_some())?;
        let command = &self.commands[index];
        let start = command.output?;
        let end = command
            .end
            .or_else(|| self.commands.get(index + 1).map(|c| c.prompt))
            .unwrap_or_else(|| self.pos(term));
        let grid = term.grid();
        let top = grid.topmost_line().0 as i64;
        let last_col = grid.columns() - 1;
        let (mut start_line, mut start_col) = (self.line(start), start.col);
        if start_line < top {
            (start_line, start_col) = (top, 0);
        }
        // The end mark is exclusive.
        let (end_line, end_col) = if end.col == 0 {
            (self.line(end) - 1, last_col)
        } else {
            (self.line(end), end.col - 1)
        };
        if end_line < start_line || (end_line == start_line && end_col < start_col) {
            return None;
        }
        Some((
            Point::new(Line(start_line as i32), Column(start_col)),
            Point::new(Line(end_line as i32), Column(end_col.min(last_col))),
        ))
    }

    /// Where the most recent command's line is: the line its shell reported
    /// (OSC 633 `E`), or else the text from its `B` mark to its `C` mark, for
    /// the most recent command with either. `None` when there is none, or
    /// when its `B` mark has left the scrollback (an older command is never
    /// taken instead), or when that text is empty.
    pub fn last_command_line<T>(&self, term: &Term<T>) -> Option<LineSource> {
        let command = self
            .commands
            .iter()
            .rev()
            .find(|c| c.line.is_some() || (c.input.is_some() && c.output.is_some()))?;
        if let Some(line) = &command.line {
            return Some(LineSource::Reported(line.clone()));
        }
        let (start, end) = (command.input?, command.output?);
        let grid = term.grid();
        let top = grid.topmost_line().0 as i64;
        let last_col = grid.columns() - 1;
        let start_line = self.line(start);
        if start_line < top {
            return None;
        }
        // The output mark is exclusive.
        let (end_line, end_col) = if end.col == 0 {
            (self.line(end) - 1, last_col)
        } else {
            (self.line(end), end.col - 1)
        };
        if end_line < start_line || (end_line == start_line && end_col < start.col) {
            return None;
        }
        Some(LineSource::Span(
            Point::new(Line(start_line as i32), Column(start.col.min(last_col))),
            Point::new(Line(end_line as i32), Column(end_col.min(last_col))),
        ))
    }

    /// Line ranges (inclusive, grid lines) to mark as failed, for commands
    /// overlapping lines `top..=bottom`.
    pub fn failed_spans(&self, top: i64, bottom: i64) -> Vec<(i64, i64)> {
        let mut spans = Vec::new();
        for c in self.commands.iter().rev() {
            let first = self.line(c.prompt);
            let last = c.input.map(|p| self.line(p)).unwrap_or(first).max(first);
            if last < top {
                break;
            }
            if c.failed() && first <= bottom {
                spans.push((
                    first.max(self.line(Pos {
                        line: self.top,
                        col: 0,
                    })),
                    last,
                ));
            }
        }
        spans
    }
}

/// Where a command's line comes from ([`Marks::last_command_line`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineSource {
    /// The line the shell reported with OSC 633 `E`.
    Reported(String),
    /// The grid text between its `B` and `C` marks, both points inclusive.
    Span(Point, Point),
}

impl LineSource {
    /// The command line as text: a reported line as it is, a span read from
    /// `term` (wrapped rows joined) with leading and trailing whitespace
    /// removed. `None` when that leaves nothing.
    pub fn text<T>(self, term: &Term<T>) -> Option<String> {
        let text = match self {
            LineSource::Reported(line) => line,
            LineSource::Span(start, end) => term.bounds_to_string(start, end).trim().to_string(),
        };
        (!text.is_empty()).then_some(text)
    }
}

// ---- parser -----------------------------------------------------------------

/// The vte processor plus the OSC 133 scanner, fed through [`Parser::advance`].
pub struct Parser {
    processor: Processor<StdSyncHandler>,
    scanner: Scanner,
}

impl Parser {
    /// A parser whose directory reports are read in `style`, the path style
    /// of the platform the terminal's program runs on.
    pub fn new(style: PathStyle) -> Self {
        Self {
            processor: Processor::default(),
            scanner: Scanner::new(style),
        }
    }

    /// When a synchronized update (mode 2026) that is buffering output
    /// must be flushed, if one is.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.processor.sync_timeout().sync_timeout()
    }

    /// Runs `bytes` through the processor into `term`, recording marks.
    pub fn advance<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        marks: &Mutex<Marks>,
        bytes: &[u8],
    ) {
        let mut fed = 0;
        let mut scanned = 0;
        while scanned < bytes.len() {
            let Some((offset, split)) = self.scanner.scan(&bytes[scanned..]) else {
                break;
            };
            let at = scanned + offset;
            scanned = at + 1;
            if split.before() {
                self.feed(term, marks, &bytes[fed..at]);
                self.end_sync(term, marks);
                if split == Split::AltScreen && !term.mode().contains(TermMode::ALT_SCREEN) {
                    let mut marks = marks.lock();
                    marks.alt_snapshot = Some(marks.snapshot(term));
                    marks.alt_resized = false;
                }
                if let Split::Erase { above } = split {
                    marks.lock().erase(term, above);
                }
                self.feed(term, marks, &bytes[at..=at]);
            } else {
                self.feed(term, marks, &bytes[fed..=at]);
                match split {
                    Split::Mark(mark) => {
                        self.end_sync(term, marks);
                        let line = self.scanner.line.take();
                        let mut marks = marks.lock();
                        // A line on an output mark is the command's, set
                        // before the mark makes any later one too late; on
                        // the alternate screen it goes with its mark.
                        if let Some(line) = line
                            && !term.mode().contains(TermMode::ALT_SCREEN)
                        {
                            marks.set_line(line);
                        }
                        marks.record(term, mark);
                    }
                    Split::Reset => marks.lock().clear(),
                    Split::Cwd => marks.lock().reported_dir = self.scanner.cwd.take(),
                    Split::CommandLine => {
                        if let Some(line) = self.scanner.line.take() {
                            marks.lock().set_line(line);
                        }
                    }
                    Split::AltScreen | Split::ClearHistory | Split::Erase { .. } => {}
                }
            }
            fed = scanned;
        }
        self.feed(term, marks, &bytes[fed..]);
    }

    /// Applies a buffered synchronized update now (its timeout passed).
    pub fn stop_sync<T: EventListener>(&mut self, term: &mut Term<T>, marks: &Mutex<Marks>) {
        let probe = Probe::new(term);
        self.processor.stop_sync(term);
        marks.lock().track(term, probe);
    }

    /// Ends a synchronized update early so the cursor is current.
    fn end_sync<T: EventListener>(&mut self, term: &mut Term<T>, marks: &Mutex<Marks>) {
        if self.sync_deadline().is_some() {
            self.stop_sync(term, marks);
        }
    }

    fn feed<T: EventListener>(&mut self, term: &mut Term<T>, marks: &Mutex<Marks>, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let probe = Probe::new(term);
        self.processor.advance(term, bytes);
        marks.lock().track(term, probe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The size of a test grid (Brindle's `GridSize` lives in `brindle`).
    struct GridSize {
        cols: u16,
        rows: u16,
    }

    impl Default for GridSize {
        fn default() -> Self {
            Self { cols: 80, rows: 24 }
        }
    }

    impl Dimensions for GridSize {
        fn total_lines(&self) -> usize {
            self.rows as usize
        }
        fn screen_lines(&self) -> usize {
            self.rows as usize
        }
        fn columns(&self) -> usize {
            self.cols as usize
        }
    }

    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term;

    #[test]
    fn a_parser_keeps_the_path_style_it_was_given() {
        for style in [PathStyle::Posix, PathStyle::Windows] {
            assert_eq!(Parser::new(style).scanner.style, style);
        }
    }

    fn scan_all(input: &[&[u8]]) -> Vec<Split> {
        let mut scanner = Scanner::new(PathStyle::Posix);
        let mut found = Vec::new();
        for chunk in input {
            let mut rest: &[u8] = chunk;
            while let Some((i, split)) = scanner.scan(rest) {
                found.push(split);
                rest = &rest[i + 1..];
            }
        }
        found
    }

    #[test]
    fn scanner_finds_each_kind() {
        let marks =
            scan_all(&[b"\x1b]133;A\x07$ \x1b]133;B\x1b\\ls\r\n\x1b]133;C\x07out\x1b]133;D;2\x07"]);
        assert_eq!(
            marks,
            [
                Split::Mark(Mark::PromptStart),
                Split::Mark(Mark::CommandStart),
                Split::Mark(Mark::OutputStart),
                Split::Mark(Mark::CommandEnd(Some(2)))
            ]
        );
    }

    #[test]
    fn exit_status_parsing() {
        assert_eq!(parse_mark(b"133;D"), Some(Mark::CommandEnd(None)));
        assert_eq!(parse_mark(b"133;D;x"), Some(Mark::CommandEnd(None)));
        assert_eq!(parse_mark(b"133;D;-1"), Some(Mark::CommandEnd(Some(-1))));
        assert_eq!(
            parse_mark(b"133;D;130;aid=7"),
            Some(Mark::CommandEnd(Some(130)))
        );
        assert_eq!(parse_mark(b"133;A;click_events=1"), Some(Mark::PromptStart));
        assert_eq!(parse_mark(b"133;P;k=i"), None);
        assert_eq!(parse_mark(b"1337;A"), None);
        assert_eq!(parse_mark(b"2;133;A"), None);
    }

    #[test]
    fn scanner_ignores_lookalikes() {
        // Inside a DCS string, in a title, after CAN, and an over-long OSC
        // whose prefix still parses.
        assert!(
            scan_all(&[b"\x1bPq\x1b]133;A\x07"]).len() == 1,
            "ESC ends the DCS, then the OSC is real"
        );
        assert!(scan_all(&[b"\x1b]2;133;A\x07"]).is_empty());
        assert!(scan_all(&[b"\x1b]133\x18;A\x07"]).is_empty());
        assert!(
            scan_all(&[b"\x1b_133;A\x07\x1b\\"]).is_empty(),
            "APC is not an OSC"
        );
        let long = [b"\x1b]133;D;1;".as_slice(), &[b'x'; 200], b"\x07"].concat();
        assert_eq!(scan_all(&[&long]), [Split::Mark(Mark::CommandEnd(Some(1)))]);
    }

    #[test]
    fn scanner_finds_screen_sequences() {
        assert_eq!(
            scan_all(&[b"\x1b[?1049h\x1b[?25;1049l\x1b[?2026h"]),
            [Split::AltScreen, Split::AltScreen]
        );
        assert_eq!(
            scan_all(&[b"\x1b[2J\x1b[3J\x1b[J\x1b[0J\x1b[1J\x1b[?J\x1b[K"]),
            [
                Split::ClearHistory,
                Split::Erase { above: false },
                Split::Erase { above: false },
                Split::Erase { above: true }
            ]
        );
        assert_eq!(scan_all(&[b"\x1bc\x1b(c"]), [Split::Reset]);
    }

    #[test]
    fn scanner_split_anywhere() {
        let input = b"x\x1b]133;D;42\x1b\\y";
        for cut in 0..=input.len() {
            let (a, b) = input.split_at(cut);
            assert_eq!(
                scan_all(&[a, b]),
                [Split::Mark(Mark::CommandEnd(Some(42)))],
                "cut at {cut}"
            );
        }
    }

    // ---- working-directory reports ----------------------------------------------

    #[test]
    fn osc7_paths_are_percent_decoded() {
        let posix = PathStyle::Posix;
        assert_eq!(
            reported_dir(b"7;file://host/home/u/My%20Dir", posix).as_deref(),
            Some("/home/u/My Dir")
        );
        assert_eq!(
            reported_dir(b"7;file:///srv/www", posix).as_deref(),
            Some("/srv/www")
        );
        assert_eq!(
            reported_dir(b"7;file://host/caf%C3%A9", posix).as_deref(),
            Some("/café")
        );
        assert_eq!(reported_dir(b"7;file://host/bad%2", posix), None);
        assert_eq!(reported_dir(b"7;http://host/x", posix), None);
    }

    #[test]
    fn reported_dirs_are_absolute_in_either_path_style_for_any_body() {
        use crate::fuzz::{XorShift, osc_body};
        let mut rng = XorShift::new(0x7e57_c0de_0000_0004);
        let (mut posix, mut windows) = (0usize, 0usize);
        for _ in 0..5000 {
            let body = osc_body(&mut rng);
            if let Some(dir) = reported_dir(&body, PathStyle::Posix) {
                assert!(dir.starts_with('/'), "{dir:?} from {body:?}");
                posix += 1;
            }
            if let Some(dir) = reported_dir(&body, PathStyle::Windows) {
                // On a drive letter, and never a UNC or device path.
                let b = dir.as_bytes();
                let drive = matches!(b, [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic());
                assert!(drive, "{dir:?} from {body:?}");
                // And plain: one colon, the drive's, and nothing that
                // isn't part of a name.
                assert_eq!(dir.matches(':').count(), 1, "{dir:?} from {body:?}");
                assert!(
                    !dir.contains('"') && !dir.chars().any(char::is_control),
                    "{dir:?} from {body:?}"
                );
                windows += 1;
            }
            // Any body, a mark or not, must come back as a value.
            let _ = parse_mark(&body);
            if let Some(line) = parse_command_line(&body) {
                assert!(
                    !line.is_empty() && !line.chars().any(|c| c.is_control() && c != '\n'),
                    "{line:?}"
                );
            }
        }
        assert!(
            posix > 0 && windows > 0,
            "the generator never produced a directory ({posix}, {windows})"
        );
    }

    #[test]
    fn osc7_drive_paths_on_windows() {
        let windows = PathStyle::Windows;
        assert_eq!(
            reported_dir(b"7;file://pc/C:/My%20Files", windows).as_deref(),
            Some("C:\\My Files")
        );
        assert_eq!(
            reported_dir(b"7;file://pc/d:/src/", windows).as_deref(),
            Some("d:\\src\\")
        );
        assert_eq!(
            reported_dir(b"7;file:///C:/src", windows).as_deref(),
            Some("C:\\src")
        );
        // A backslash after the drive, as a shell that never converted its
        // path writes it.
        assert_eq!(
            reported_dir(br"7;file://pc/C:\src", windows).as_deref(),
            Some("C:\\src")
        );
        // A WSL shell's Linux path means nothing to Windows.
        assert_eq!(reported_dir(b"7;file://pc/home/user", windows), None);
        // A drive alone names no directory, and a digit is no drive.
        assert_eq!(reported_dir(b"7;file://pc/C:", windows), None);
        assert_eq!(reported_dir(b"7;file://pc/1:/src", windows), None);
    }

    #[test]
    fn conemu_osc9_9() {
        let windows = PathStyle::Windows;
        assert_eq!(
            reported_dir(br#"9;9;"C:\src""#, windows).as_deref(),
            Some("C:\\src")
        );
        assert_eq!(
            reported_dir(br"9;9;C:\src", windows).as_deref(),
            Some("C:\\src")
        );
        assert_eq!(
            reported_dir(b"9;9;C:/src", windows).as_deref(),
            Some("C:/src")
        );
        assert_eq!(
            reported_dir(b"9;9;/srv/www", PathStyle::Posix).as_deref(),
            Some("/srv/www")
        );
        // Relative paths and other ConEmu commands are not reports.
        assert_eq!(reported_dir(b"9;9;src", windows), None);
        assert_eq!(reported_dir(b"9;4;1;50", windows), None);
        assert_eq!(reported_dir(b"9;done", windows), None);
    }

    #[test]
    fn only_a_plain_path_from_the_platforms_root_is_an_absolute_path() {
        let (posix, windows) = (PathStyle::Posix, PathStyle::Windows);
        for path in ["/", "/home/u", "//host/share", "/C:/src", "/a:b/c\"d"] {
            assert!(is_absolute_path(path, posix), "{path}");
        }
        for path in ["", "home/u", "~", "C:\\src", "\\\\host\\share"] {
            assert!(!is_absolute_path(path, posix), "{path}");
        }
        let on_a_drive = [
            "C:\\",
            "C:\\src",
            "c:/src",
            "Z:\\a b\\c",
            "C:\\Users\\me\\tool.exe",
            "C:\\caf\u{e9}\\100%\\a%22b",
            "C:\\\\host\\share",
            "C:\\..\\..\\x",
        ];
        for path in on_a_drive {
            assert!(is_absolute_path(path, windows), "{path}");
        }
        let not_on_a_drive = [
            "",
            "C:",
            "C:src",
            "C:x.exe",
            "src",
            "\\src",
            "/src",
            "/C:/src",
            "1:\\src",
            "é:\\src",
            // A network path, however it is spelled.
            "\\\\host\\share",
            "//host/share",
            "\\\\host@80\\x",
            "\\\\host@SSL@443\\DavWWWRoot\\x",
            "\\\\?\\UNC\\host\\share",
            "\\??\\UNC\\h\\s",
            "\\Device\\Mup\\h\\s",
            "\\GLOBALROOT\\Device\\Mup\\h\\s",
            // A device or extended path.
            "\\\\?\\C:\\src",
            "\\\\.\\pipe\\x",
            "\\\\.\\C:\\src",
            "\\??\\C:\\src",
        ];
        for path in not_on_a_drive {
            assert!(!is_absolute_path(path, windows), "{path}");
        }
        // On a drive, but with what no file's name holds: a second colon (a
        // stream, another drive), a double quote, a control character.
        let not_plain = [
            "C:\\a\\b.txt:stream",
            "C:\\a\\b.txt::$DATA",
            "C:\\D:\\src",
            "C:\\:",
            "C:\\a\"b",
            "C:\\a\" \"C:\\b.exe",
            "C:\\a\nb",
            "C:\\a\0b",
            "C:\\a\x1bb",
            "C:\\a\x7fb",
            "C:\\a\u{9b}b",
            "C:/a:b",
        ];
        for path in not_plain {
            assert!(!is_absolute_path(path, windows), "{path:?}");
        }
    }

    /// A reported directory with what no directory's name holds is no
    /// report either, in the Windows style: it names no place to look at.
    #[test]
    fn a_windows_report_with_a_second_colon_a_quote_or_a_control_is_no_report() {
        let windows = PathStyle::Windows;
        let ignored: [&[u8]; 8] = [
            br"9;9;C:\src:stream",
            br"9;9;C:\D:\src",
            br#"9;9;C:\a"b"#,
            br#"9;9;"C:\a" "C:\b""#,
            b"7;file://pc/C:/src:stream",
            b"7;file://pc/C:/a%22b",
            b"7;file://pc/C:/a%0Ab",
            b"7;file://pc/C:/a%C2%9Bb",
        ];
        for body in ignored {
            assert_eq!(
                reported_dir(body, windows),
                None,
                "{:?}",
                String::from_utf8_lossy(body)
            );
        }
        // What the path style doesn't forbid stays a report elsewhere.
        assert_eq!(
            reported_dir(b"7;file://h/a:b/c%22d", PathStyle::Posix).as_deref(),
            Some("/a:b/c\"d")
        );
    }

    /// The Windows style takes a directory only on a drive letter. A UNC
    /// path, an extended or device path and a WebDAV path are no report at
    /// all, whichever sequence carries them and however OSC 7 spells them.
    #[test]
    fn a_windows_report_that_is_not_on_a_drive_letter_is_no_report() {
        let windows = PathStyle::Windows;
        let ignored: [&[u8]; 16] = [
            br"9;9;\\host\share",
            br#"9;9;"\\host\share""#,
            br"9;9;\\?\UNC\h\s",
            br"9;9;\\?\C:\src",
            br"9;9;\\.\pipe\x",
            br"9;9;\\host@80\x",
            br"9;9;\\host@SSL@443\DavWWWRoot\x",
            b"9;9;//host/share",
            // OSC 7 paths that would become one once `/` is `\`.
            b"7;file://x//host/share",
            b"7;file:////host/share",
            b"7;file://///host/share",
            b"7;file://x//host@80/x",
            b"7;file://x//?/UNC/host/share",
            b"7;file://x//./pipe/x",
            // The same, with the backslashes written or percent-encoded.
            br"7;file://x/\\host\share",
            b"7;file://x/%5C%5Chost%5Cshare",
        ];
        for body in ignored {
            assert_eq!(
                reported_dir(body, windows),
                None,
                "{:?}",
                String::from_utf8_lossy(body)
            );
        }
    }

    /// An ignored report leaves the directory reported before it.
    #[test]
    fn a_report_that_is_not_on_a_drive_letter_keeps_the_previous_directory() {
        let ignored = [
            "\x1b]9;9;\\\\host\\share\x1b\\",
            "\x1b]9;9;\\\\?\\UNC\\h\\s\x1b\\",
            "\x1b]9;9;\\\\.\\pipe\\x\x1b\\",
            "\x1b]9;9;\\\\host@80\\x\x1b\\",
            "\x1b]7;file://x//host/share\x1b\\",
            "\x1b]7;file:////host/share\x07",
        ];
        let mut h = Harness::new(PathStyle::Windows, 20, 5, 100);
        h.feed(b"\x1b]9;9;C:\\src\x1b\\");
        for report in ignored {
            h.feed(report.as_bytes());
            assert_eq!(
                h.marks.lock().reported_dir(),
                Some(Path::new("C:\\src")),
                "{report:?}"
            );
        }
        // The next drive-letter report replaces it, as before.
        h.feed(b"\x1b]7;file://pc/D:/work\x1b\\");
        assert_eq!(h.marks.lock().reported_dir(), Some(Path::new("D:\\work")));
    }

    #[test]
    fn each_path_style_ignores_the_other_styles_reports() {
        // A Windows directory is not absolute to a POSIX program, and a
        // drive in an OSC 7 URI is just a directory named `C:`.
        assert_eq!(reported_dir(br"9;9;C:\src", PathStyle::Posix), None);
        assert_eq!(
            reported_dir(b"7;file://pc/C:/x", PathStyle::Posix).as_deref(),
            Some("/C:/x")
        );
        // A Linux path means nothing to a Windows program.
        assert_eq!(
            reported_dir(b"7;file://pc/home/user", PathStyle::Windows),
            None
        );
    }

    #[test]
    fn the_latest_report_is_kept_in_either_path_style() {
        // (style, OSC 7 path, OSC 9;9 path, the directory each reports)
        let cases = [
            (PathStyle::Posix, "one", "/two", "/one", "/two"),
            (
                PathStyle::Windows,
                "C:/one",
                "C:\\two",
                "C:\\one",
                "C:\\two",
            ),
        ];
        for (style, osc7, osc9, first, second) in cases {
            let mut h = Harness::new(style, 20, 5, 100);
            let dir = |h: &Harness| {
                h.marks
                    .lock()
                    .reported_dir()
                    .and_then(Path::to_str)
                    .map(str::to_owned)
            };
            h.feed(format!("\x1b]7;file://host/{osc7}\x1b\\").as_bytes());
            assert_eq!(dir(&h).as_deref(), Some(first), "{style:?}");
            h.feed(format!("text\x1b]9;9;\"{osc9}\"\x07more").as_bytes());
            assert_eq!(dir(&h).as_deref(), Some(second), "{style:?}");
            assert_eq!(
                h.text(0),
                "textmore",
                "{style:?}: the reports print nothing"
            );
            // A reset clears marks, not the directory.
            h.feed(b"\x1bc");
            assert_eq!(dir(&h).as_deref(), Some(second), "{style:?}");
        }
    }

    #[test]
    fn posix_parser_keeps_remote_osc7_paths_on_any_host() {
        // A remote Linux terminal must read `/var/log`, not a Windows path,
        // even when Brindle itself runs on Windows.
        let mut h = Harness::new(PathStyle::Posix, 80, 24, 0);
        h.feed(b"\x1b]7;file://remote-host/var/log\x07");
        assert_eq!(h.marks.lock().reported_dir(), Some(Path::new("/var/log")));
        h.feed(b"\x1b]7;file://remote-host/home/u/My%20Dir/caf%C3%A9\x1b\\");
        assert_eq!(
            h.marks.lock().reported_dir(),
            Some(Path::new("/home/u/My Dir/café"))
        );
    }

    // ---- against a real Term ------------------------------------------------------

    struct Harness {
        term: Term<VoidListener>,
        parser: Parser,
        marks: Mutex<Marks>,
    }

    impl Harness {
        fn new(style: PathStyle, cols: u16, rows: u16, history: usize) -> Self {
            let size = GridSize { cols, rows };
            let config = term::Config {
                scrolling_history: history,
                ..Default::default()
            };
            let term = Term::new(config, &size, VoidListener);
            Harness {
                term,
                parser: Parser::new(style),
                marks: Mutex::default(),
            }
        }

        fn feed(&mut self, bytes: &[u8]) -> &mut Self {
            self.parser.advance(&mut self.term, &self.marks, bytes);
            self
        }

        /// A full command: prompt, `cmd`, then `lines` lines of output.
        fn command(&mut self, cmd: &str, lines: usize, exit: i32) -> &mut Self {
            let mut out = format!("\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C\x07");
            for i in 0..lines {
                out.push_str(&format!("{cmd}-{i}\r\n"));
            }
            out.push_str(&format!("\x1b]133;D;{exit}\x07"));
            self.feed(out.as_bytes())
        }

        fn text(&self, line: i64) -> String {
            let grid = self.term.grid();
            let row = &grid[Line(line as i32)];
            let s: String = (0..grid.columns()).map(|c| row[Column(c)].c).collect();
            s.trim_end().to_string()
        }

        /// The text on each prompt's line.
        fn prompts(&self) -> Vec<String> {
            let marks = self.marks.lock();
            marks.prompt_lines().map(|l| self.text(l)).collect()
        }

        fn resize(&mut self, cols: u16, rows: u16) {
            let size = GridSize { cols, rows };
            self.marks.lock().resize(&mut self.term, size);
        }
    }

    #[test]
    fn marks_follow_scrolling() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("one", 3, 0)
            .command("two", 30, 1)
            .feed(b"\x1b]133;A\x07$ ");
        assert_eq!(h.prompts(), ["$ one", "$ two", "$"]);
        let marks = h.marks.lock();
        let two = &marks.commands()[1];
        assert!(two.failed());
        assert_eq!(h.text(marks.line(two.output.unwrap())), "two-0");
    }

    #[test]
    fn marks_survive_full_history() {
        for history in [0, 5, 50] {
            let mut h = Harness::new(PathStyle::Posix, 20, 6, history);
            for i in 0..20 {
                h.command(&format!("c{i}"), 2, 0);
            }
            h.feed(b"\x1b]133;A\x07$ ");
            let prompts = h.prompts();
            assert!(prompts.len() >= 2, "history {history}: {prompts:?}");
            // Whatever is kept is exactly the latest prompts, in order.
            let expected: Vec<String> = (20 - (prompts.len() - 1)..20)
                .map(|i| format!("$ c{i}"))
                .chain(["$".to_string()])
                .collect();
            assert_eq!(prompts, expected, "history {history}");
        }
    }

    #[test]
    fn marks_split_across_reads() {
        let input = b"ab\r\ncd\r\n\x1b]133;A\x07$ x";
        for cut in 0..=input.len() {
            let mut h = Harness::new(PathStyle::Posix, 10, 4, 10);
            let (a, b) = input.split_at(cut);
            h.feed(a).feed(b);
            assert_eq!(h.prompts(), ["$ x"], "cut at {cut}");
            assert_eq!(h.marks.lock().commands()[0].prompt.col, 0);
        }
    }

    #[test]
    fn clear_and_reset_forget_marks() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("one", 10, 0).command("two", 1, 0);
        h.feed(b"\x1b[H\x1b[2J\x1b[3J").command("three", 0, 0);
        assert_eq!(h.prompts(), ["$ three"]);
        // CSI 3 J on its own keeps what's on screen.
        h.feed(b"\x1b[3J");
        assert_eq!(h.prompts(), ["$ three"]);
        h.feed(b"\x1bc");
        assert!(h.prompts().is_empty());
    }

    /// tmux's `clear` (`CSI H CSI J CSI 3 J`) erases the screen in place.
    /// The prompt `clear` was typed at used to keep its mark on the blank
    /// row, so after scrolling it sat between the next prompts and caught
    /// Jump to Next Prompt.
    #[test]
    fn erase_in_place_forgets_prompts() {
        let mut h = Harness::new(PathStyle::Posix, 20, 8, 100);
        h.command("old", 3, 0);
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07clear\r\n\x1b]133;C\x07\x1b[H\x1b[J\x1b[3J\x1b]133;D;0\x07");
        h.command("seq", 12, 0)
            .command("false", 0, 1)
            .feed(b"\x1b]133;A\x07$ ");
        assert_eq!(h.prompts(), ["$ seq", "$ false", "$"]);
        let marks = h.marks.lock();
        let lines: Vec<i64> = marks.prompt_lines().collect();
        // Up from the bottom reaches `seq`; down from there reaches `false`.
        let up = marks.jump_target(0, true).unwrap();
        assert_eq!(up, lines[0]);
        assert_eq!(marks.jump_target(up, false), Some(lines[1]));
    }

    /// Shells erase below the cursor after drawing a prompt (zsh, fish,
    /// oh-my-posh): that prompt keeps its mark.
    #[test]
    fn erase_after_prompt_keeps_it() {
        let mut h = Harness::new(PathStyle::Posix, 20, 8, 100);
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07\x1b[J");
        assert_eq!(h.prompts(), ["$"]);
        // Erasing from the prompt's own start (cursor back at column 0) drops it.
        h.feed(b"\r\x1b[J");
        assert!(h.prompts().is_empty());
        // CSI 1 J drops prompts above the cursor.
        h.command("one", 1, 0)
            .feed(b"\x1b]133;A\x07$ two\r\n\x1b[1J");
        assert!(h.prompts().is_empty());
    }

    #[test]
    fn clear_scrollback_prunes() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("one", 10, 0).command("two", 1, 0);
        h.term.grid_mut().clear_history();
        h.marks.lock().prune(&h.term);
        assert_eq!(h.prompts(), ["$ two"]);
    }

    #[test]
    fn grouping_rules() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        // Enter on an empty line: D without C is ignored.
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07\r\n\x1b]133;D;1\x07");
        assert!(!h.marks.lock().commands()[0].failed());
        // A prompt redrawn on the same line replaces the mark.
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07\r\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(h.marks.lock().commands().len(), 2);
        h.feed(b"false\r\n\x1b]133;C\x07\x1b]133;D;1\x07\x1b]133;D;0\x07");
        let marks = h.marks.lock();
        assert_eq!(marks.commands()[1].exit, Some(1), "a second D is ignored");
    }

    #[test]
    fn mark_inside_synchronized_update() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.feed(b"\x1b[?2026hline\r\n\x1b]133;A\x07$ y\x1b[?2026l");
        assert_eq!(h.prompts(), ["$ y"]);
    }

    #[test]
    fn marks_ignored_on_alternate_screen() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("vim", 0, 0)
            .feed(b"\x1b[?1049h\x1b]133;A\x07x\x1b[?1049l");
        assert_eq!(h.prompts(), ["$ vim"]);
    }

    #[test]
    fn resize_reflows_marks() {
        let mut h = Harness::new(PathStyle::Posix, 10, 6, 100);
        h.command("aaaaaaaaaaaaaaa", 2, 1)
            .command("b", 1, 0)
            .feed(b"\x1b]133;A\x07$ ");
        let before = h.prompts();
        assert_eq!(before, ["$ aaaaaaaa", "$ b", "$"]);
        h.resize(6, 6);
        assert_eq!(h.prompts(), ["$ aaaa", "$ b", "$"]);
        h.resize(30, 6);
        assert_eq!(h.prompts(), ["$ aaaaaaaaaaaaaaa", "$ b", "$"]);
        let marks = h.marks.lock();
        let first = &marks.commands()[0];
        assert_eq!(
            h.text(marks.line(first.output.unwrap())),
            "aaaaaaaaaaaaaaa-0"
        );
    }

    #[test]
    fn resize_on_alternate_screen() {
        let mut h = Harness::new(PathStyle::Posix, 10, 6, 100);
        h.command("aaaaaaaaaaaaaaa", 2, 1)
            .command("b", 1, 0)
            .feed(b"\x1b]133;A\x07$ ");
        h.feed(b"\x1b[?1049hfullscreen");
        h.resize(6, 8);
        h.feed(b"\x1b[?1049l");
        assert_eq!(h.prompts(), ["$ aaaa", "$ b", "$"]);
    }

    #[test]
    fn reverse_index_at_top() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("one", 0, 0).feed(b"\x1b]133;A\x07$ two");
        // Scroll the screen down by two (reverse index at the top).
        h.feed(b"\x1b[H\x1bM\x1bM");
        assert_eq!(h.prompts(), ["$ one", "$ two"]);
    }

    #[test]
    fn queries() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("one", 10, 1).feed(
            b"\x1b]133;A\x07$ \x1b]133;B\x07printf\r\n\x1b]133;C\x07a\r\nb\r\n\x1b]133;D;0\x07",
        );
        h.feed(b"\x1b]133;A\x07$ ");
        let marks = h.marks.lock();
        let lines: Vec<i64> = marks.prompt_lines().collect();
        // Five rows: the last two prompts are on screen, the first in history.
        assert!(lines[0] < 0 && lines[1] > 0, "{lines:?}");
        assert_eq!(marks.jump_target(0, true), Some(lines[0]));
        assert_eq!(marks.jump_target(lines[2] + 1, true), Some(lines[2]));
        assert_eq!(marks.jump_target(lines[2], true), Some(lines[1]));
        assert_eq!(marks.jump_target(lines[0], true), None);
        assert_eq!(marks.jump_target(lines[0], false), Some(lines[1]));
        assert_eq!(marks.jump_target(lines[2], false), None);
        let (start, end) = marks.last_output(&h.term).unwrap();
        assert_eq!(h.term.bounds_to_string(start, end), "a\nb");
        let spans = marks.failed_spans(lines[0], lines[0] + 4);
        assert_eq!(spans, [(lines[0], lines[0])]);
        assert!(marks.failed_spans(lines[1], lines[2]).is_empty());
    }

    #[test]
    fn empty_output_selects_nothing() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.command("true", 0, 0).feed(b"\x1b]133;A\x07$ ");
        assert!(h.marks.lock().last_output(&h.term).is_none());
    }

    /// The byte pattern a real interactive bash sends with oh-my-posh and
    /// `brindle --shell-integration bash` loaded, as captured from a pty
    /// (user name and paths replaced): a two-line powerline prompt in
    /// truecolor, A right after bracketed paste is turned on, B before
    /// readline's `CSI K`, and C after `CSI ? 2004 l` and a carriage return.
    fn omp_prompt() -> Vec<u8> {
        let mut p =
            b"\x1b[?2004h\x1b]133;A\x07\x1b[0m\x1b[38;2;255;255;255;49m\x1b[7m\xee\x82\xb0\x1b[0m"
                .to_vec();
        p.extend_from_slice(
            b"\x1b[48;2;255;255;255m\x1b[38;2;16;14;35m user@host \x1b[0m\x1b[48;2;145;221;255m",
        );
        p.extend_from_slice(b"\x1b[38;2;16;14;35m ~ \xee\x82\xb1 src \x1b[0m\x1b[38;2;149;255;164m\xee\x82\xb0\x1b[0m\r\n");
        p.extend_from_slice(b"\x1b[38;2;0;122;204m\xe2\x9d\xaf \x1b[0m\x1b]133;B\x07");
        p
    }

    fn omp_command(cmd: &str, output: &str, exit: i32) -> Vec<u8> {
        let mut out = omp_prompt();
        out.extend_from_slice(
            format!("\x1b[K{cmd}\r\n\x1b[?2004l\r\x1b]133;C\x07{output}\x1b]133;D;{exit}\x07")
                .as_bytes(),
        );
        out
    }

    /// Regression for a report that prompt jumps fell back to line
    /// scrolling in a local tab running this prompt: the marks must be
    /// recorded, survive a resize, and drive up then down.
    #[test]
    fn oh_my_posh_bash_prompts() {
        let mut h = Harness::new(PathStyle::Posix, 80, 30, 10_000);
        let seq: String = (1..=60).map(|i| format!("{i}\r\n")).collect();
        let mut bytes = omp_command("seq 1 60", &seq, 0);
        bytes.extend(omp_command("false", "", 1));
        bytes.extend(omp_prompt());
        // Delivered in small reads, as a PTY does.
        for chunk in bytes.chunks(37) {
            h.feed(chunk);
        }
        h.resize(90, 32);
        let marks = h.marks.lock();
        let lines: Vec<i64> = marks.prompt_lines().collect();
        assert_eq!(lines.len(), 3, "{:?}", marks.commands());
        assert!(h.text(lines[0]).contains("user@host"));
        assert_eq!(h.text(lines[1] + 1), "\u{276f} false");
        assert!(marks.commands()[1].failed() && !marks.commands()[0].failed());
        let up = marks
            .jump_target(0, true)
            .expect("a prompt above the bottom view");
        assert_eq!(up, lines[0]);
        assert_eq!(marks.jump_target(up, false), Some(lines[1]));
    }

    // ---- OSC 633 ----------------------------------------------------------------

    #[test]
    fn vscode_marks_are_the_same_marks() {
        assert_eq!(parse_mark(b"633;A"), Some(Mark::PromptStart));
        assert_eq!(parse_mark(b"633;B"), Some(Mark::CommandStart));
        assert_eq!(parse_mark(b"633;C"), Some(Mark::OutputStart));
        assert_eq!(parse_mark(b"633;D"), Some(Mark::CommandEnd(None)));
        assert_eq!(parse_mark(b"633;D;1"), Some(Mark::CommandEnd(Some(1))));
        // The other kinds are no mark, and neither is a lookalike number.
        for body in [
            &b"633;E;ls"[..],
            b"633;F",
            b"633;G",
            b"633;H",
            b"633;P;IsWindows=True",
            b"6330;A",
            b"63;A",
        ] {
            assert_eq!(
                parse_mark(body),
                None,
                "{:?}",
                String::from_utf8_lossy(body)
            );
        }
        let found = scan_all(&[
            b"\x1b]633;A\x07$ \x1b]633;B\x07ls\r\n\x1b]633;F\x07\x1b]633;C\x07\x1b]633;D;1\x07",
        ]);
        assert_eq!(
            found,
            [
                Split::Mark(Mark::PromptStart),
                Split::Mark(Mark::CommandStart),
                Split::Mark(Mark::OutputStart),
                Split::Mark(Mark::CommandEnd(Some(1)))
            ]
        );
    }

    #[test]
    fn a_vscode_command_records_its_exit_status_and_its_prompt() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.feed(b"\x1b]633;A\x07$ \x1b]633;B\x07false\r\n\x1b]633;C\x07\x1b]633;D;1\x07\x1b]633;A\x07$ ");
        h.feed(b"\x1b]633;P;IsWindows=True\x07\x1b]633;F\x07");
        assert_eq!(h.prompts(), ["$ false", "$"]);
        let marks = h.marks.lock();
        assert!(marks.commands()[0].failed());
        let lines: Vec<i64> = marks.prompt_lines().collect();
        assert_eq!(marks.jump_target(lines[1], true), Some(lines[0]));
        assert_eq!(h.text(0), "$ false", "the marks print nothing");
    }

    /// A shell whose prompt emits both integrations' marks (VS Code's
    /// scripts nested in Brindle's) makes one command of them.
    #[test]
    fn a_doubled_133_and_633_prompt_is_one_command() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.feed(b"\x1b]133;A\x07\x1b]633;A\x07$ \x1b]133;B\x07\x1b]633;B\x07ls\r\n");
        h.feed(
            b"\x1b]633;E;ls\x07\x1b]133;C\x07\x1b]633;C\x07out\r\n\x1b]633;D;0\x07\x1b]133;D;0\x07",
        );
        let marks = h.marks.lock();
        assert_eq!(marks.commands().len(), 1, "{:?}", marks.commands());
        let c = &marks.commands()[0];
        assert_eq!((c.exit, c.line.as_deref()), (Some(0), Some("ls")));
        assert_eq!(h.text(marks.line(c.output.unwrap())), "out");
    }

    #[test]
    fn vscode_escapes_decode() {
        let decode = |s: &[u8]| decode_vscode(s);
        assert_eq!(decode(b"echo a\\x3bb").as_deref(), Some("echo a;b"));
        assert_eq!(decode(b"a\\\\b").as_deref(), Some("a\\b"));
        assert_eq!(
            decode(b"\\\\x3b").as_deref(),
            Some("\\x3b"),
            "an escaped backslash ends its escape"
        );
        assert_eq!(
            decode(b"\\x3B\\x5C\\x0a").as_deref(),
            Some(";\\\n"),
            "either case"
        );
        assert_eq!(
            decode(b"caf\\xc3\\xa9").as_deref(),
            Some("café"),
            "bytes of a UTF-8 character"
        );
        // What isn't one of the two escapes stays as it was written.
        for kept in ["\\q", "\\x4", "\\xzz", "\\x+f", "end\\", "\\"] {
            assert_eq!(decode(kept.as_bytes()).as_deref(), Some(kept));
        }
        assert_eq!(decode(b"\\xff"), None, "not UTF-8");
        assert_eq!(decode(b"\\xc3"), None, "half a character");
    }

    #[test]
    fn encoded_lines_decode_to_themselves() {
        for line in [
            "make test",
            "echo \"a;b\" \\ c",
            "two\nlines",
            "a;;b;",
            "\\x3b",
            "caf\u{e9} \u{1f600}",
            "\u{85}",
        ] {
            let encoded = encode_vscode(line);
            assert!(
                !encoded.contains(';') && !encoded.chars().any(char::is_control),
                "{encoded:?}"
            );
            assert_eq!(decode_vscode(encoded.as_bytes()).as_deref(), Some(line));
        }
        assert_eq!(encode_vscode("a;b\\c\n"), "a\\x3bb\\\\c\\x0a");
    }

    #[test]
    fn command_line_reports() {
        let line = |s: &[u8]| parse_command_line(s);
        assert_eq!(
            line(b"633;E;echo a\\x3bb;1f2e").as_deref(),
            Some("echo a;b"),
            "the nonce is dropped"
        );
        assert_eq!(line(b"633;E;ls").as_deref(), Some("ls"));
        assert_eq!(line(b"633;E;ls;").as_deref(), Some("ls"));
        assert_eq!(
            line(b"633;E;a\\\\;n").as_deref(),
            Some("a\\"),
            "a raw `;` after an escaped backslash"
        );
        assert_eq!(
            line(b"633;E;one\\x0atwo").as_deref(),
            Some("one\ntwo"),
            "a newline is kept"
        );
        // Controls other than a newline, text that isn't UTF-8, and nothing.
        for body in [
            &b"633;E;a\\x07b"[..],
            b"633;E;a\\x0db",
            b"633;E;a\\x1bb",
            b"633;E;a\\x7fb",
            b"633;E;a\\xc2\\x9bb",
            b"633;E;\\xff",
            b"633;E;",
            b"633;E;;nonce",
            b"633;E",
            b"133;E;ls",
            b"633;P;Cwd=/x",
        ] {
            assert_eq!(line(body), None, "{:?}", String::from_utf8_lossy(body));
        }
        assert_eq!(scan_all(&[b"\x1b]633;E;ls\x1b\\"]), [Split::CommandLine]);
    }

    #[test]
    fn vscode_cwd_reports_in_either_path_style() {
        let (posix, windows) = (PathStyle::Posix, PathStyle::Windows);
        assert_eq!(
            reported_dir(b"633;P;Cwd=/home/me/a\\x3bb", posix).as_deref(),
            Some("/home/me/a;b")
        );
        assert_eq!(
            reported_dir(b"633;P;Cwd=/srv/My Dir", posix).as_deref(),
            Some("/srv/My Dir")
        );
        assert_eq!(
            reported_dir(b"633;P;Cwd=C:\\\\src", windows).as_deref(),
            Some("C:\\src")
        );
        assert_eq!(
            reported_dir(b"633;P;Cwd=C:/src", windows).as_deref(),
            Some("C:/src")
        );
        // Not absolute in the style, a raw `;`, or another property.
        let ignored: [(&[u8], PathStyle); 9] = [
            (b"633;P;Cwd=src", posix),
            (b"633;P;Cwd=/a;b", posix),
            (b"633;P;Cwd=C:\\\\src", posix),
            (b"633;P;Cwd=/home/u", windows),
            (b"633;P;IsWindows=True", windows),
            (b"633;P;Cwd=\\xff", posix),
            // A network or device path, however it is escaped.
            (b"633;P;Cwd=\\\\\\\\host\\\\share", windows),
            (b"633;P;Cwd=\\x5c\\x5chost\\x5cshare", windows),
            (b"633;P;Cwd=\\\\\\\\?\\\\C:\\\\src", windows),
        ];
        for (body, style) in ignored {
            assert_eq!(
                reported_dir(body, style),
                None,
                "{:?} {style:?}",
                String::from_utf8_lossy(body)
            );
        }
        let mut h = Harness::new(posix, 20, 5, 100);
        h.feed(b"\x1b]633;P;Cwd=/tmp/a\\x3bb\x07");
        assert_eq!(h.marks.lock().reported_dir(), Some(Path::new("/tmp/a;b")));
        h.feed(b"\x1b]633;P;Cwd=relative\x07");
        assert_eq!(
            h.marks.lock().reported_dir(),
            Some(Path::new("/tmp/a;b")),
            "an ignored report keeps the last"
        );
    }

    /// `A`, `B`, a `633;E` for `line` (raw bytes after `E;`), then `C`.
    fn reported(h: &mut Harness, typed: &str, line: &str) {
        h.feed(
            format!("\x1b]133;A\x07$ \x1b]133;B\x07{typed}\r\n\x1b]633;E;{line}\x07\x1b]133;C\x07")
                .as_bytes(),
        );
    }

    #[test]
    fn a_line_reported_before_output_starts_is_the_commands() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        reported(&mut h, "echo a;b", "echo a\\x3bb ; 1f2e");
        h.feed(b"a\r\n\x1b]133;D;0\x07");
        assert_eq!(
            h.marks.lock().commands()[0].line.as_deref(),
            Some("echo a;b "),
            "up to the nonce's `;`"
        );
        // Reported only after `C`: too late.
        h.feed(
            b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07\x1b]633;E;ls\x07\x1b]133;D;0\x07",
        );
        assert_eq!(h.marks.lock().commands()[1].line, None);
        // With no command at all, there is nothing to set.
        let mut empty = Harness::new(PathStyle::Posix, 20, 5, 100);
        empty.feed(b"\x1b]633;E;ls\x07");
        assert!(empty.marks.lock().commands().is_empty());
    }

    #[test]
    fn output_mark_lines() {
        let line = |s: &[u8]| output_mark_line(s);
        assert_eq!(
            line(b"133;C;cmdline_url=echo%20%22a%3Bb%22").as_deref(),
            Some("echo \"a;b\"")
        );
        assert_eq!(line(b"633;C;cmdline_url=ls").as_deref(), Some("ls"));
        assert_eq!(
            line(b"133;C;aid=1;cmdline_url=two%0Alines;x").as_deref(),
            Some("two\nlines")
        );
        for body in [
            &b"133;C"[..],
            b"133;C;",
            b"133;C;cmdline=ls",
            b"133;C;cmdline_url=",
            b"133;C;cmdline_url=a%07b",
            b"133;C;cmdline_url=%ff",
            b"133;C;cmdline_url=bad%2",
            b"133;D;cmdline_url=ls",
            b"133;B;cmdline_url=ls",
        ] {
            assert_eq!(line(body), None, "{:?}", String::from_utf8_lossy(body));
        }
        // The parameter doesn't change the mark.
        assert_eq!(parse_mark(b"133;C;cmdline_url=ls"), Some(Mark::OutputStart));
    }

    /// fish 4 writes its own marks, and its `C` carries the line. The
    /// script's `E`, sent from `fish_preexec` after that `C`, comes too late
    /// and changes nothing.
    #[test]
    fn fish_4s_output_mark_reports_the_line() {
        let mut h = Harness::new(PathStyle::Posix, 30, 5, 100);
        h.feed(b"\x1b]133;A\x07\x1b]133;A;click_events=1\x1b\\$ echo \"a;b\"\r\n");
        h.feed(b"\x1b]133;C;cmdline_url=echo%20%22a%3Bb%22\x1b\\\x1b]633;E;other\x07\x1b]133;C\x07a;b\r\n\x1b]133;D;0\x07");
        let marks = h.marks.lock();
        assert_eq!(marks.commands().len(), 1);
        assert_eq!(marks.commands()[0].line.as_deref(), Some("echo \"a;b\""));
        drop(marks);
        assert_eq!(last_line(&h).as_deref(), Some("echo \"a;b\""));
        // On the alternate screen the mark, and so its line, is ignored.
        h.feed(b"\x1b]133;A\x07$ \x1b[?1049h\x1b]133;C;cmdline_url=vim\x07\x1b[?1049l");
        assert_eq!(
            h.marks
                .lock()
                .commands()
                .back()
                .and_then(|c| c.line.as_deref()),
            None
        );
    }

    #[test]
    fn a_redrawn_prompt_forgets_a_reported_line() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07\x1b]633;E;old\x07\r\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(h.marks.lock().commands()[0].line, None);
    }

    #[test]
    fn a_line_in_an_overflowed_sequence_is_ignored() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        let long = "x".repeat(OSC_KEEP);
        reported(&mut h, "x", &long);
        assert_eq!(
            h.marks.lock().commands()[0].line,
            None,
            "{} bytes of body",
            long.len() + 6
        );
        // At the limit, the body (`633;E;` included) still fits.
        let fits = "y".repeat(OSC_KEEP - 6);
        reported(&mut h, "y", &fits);
        assert_eq!(
            h.marks.lock().commands()[1].line.as_deref(),
            Some(fits.as_str())
        );
    }

    #[test]
    fn a_reported_line_split_anywhere() {
        let input = b"\x1b]133;A\x07$ \x1b]133;B\x07\x1b]633;E;a\\x3bb\x1b\\\x1b]133;C\x07";
        for cut in 0..=input.len() {
            let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
            let (a, b) = input.split_at(cut);
            h.feed(a).feed(b);
            assert_eq!(
                h.marks.lock().commands()[0].line.as_deref(),
                Some("a;b"),
                "cut at {cut}"
            );
        }
    }

    fn last_line(h: &Harness) -> Option<String> {
        h.marks
            .lock()
            .last_command_line(&h.term)
            .and_then(|source| source.text(&h.term))
    }

    #[test]
    fn a_prompt_mark_is_what_shows_a_shell_with_integration() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 100);
        assert!(!h.marks.lock().prompt_seen());
        // Marks after the prompt's own, and a reported directory, don't count.
        h.feed(b"\x1b]7;file:///tmp\x07\x1b]133;B\x07ls\r\n\x1b]133;C\x07\x1b]133;D;0\x07");
        assert!(!h.marks.lock().prompt_seen());
        h.feed(b"\x1b]633;A\x07");
        assert!(h.marks.lock().prompt_seen());
        // It stays once the marks are gone, and for a prompt on the alternate screen.
        h.marks.lock().clear();
        assert!(h.marks.lock().commands().is_empty());
        assert!(h.marks.lock().prompt_seen());
        let mut alt = Harness::new(PathStyle::Posix, 20, 5, 100);
        alt.feed(b"\x1b[?1049h\x1b]133;A\x07");
        assert!(alt.marks.lock().prompt_seen());
    }

    #[test]
    fn the_last_command_line_prefers_the_reported_line() {
        // A prompt that wraps: the screen holds the line across two rows.
        let mut h = Harness::new(PathStyle::Posix, 10, 5, 100);
        reported(&mut h, "git commit -m \"x\"", "git commit -m \"x\"");
        let marks = h.marks.lock();
        assert_eq!(
            marks.last_command_line(&h.term),
            Some(LineSource::Reported("git commit -m \"x\"".into()))
        );
        drop(marks);
        assert_eq!(last_line(&h).as_deref(), Some("git commit -m \"x\""));
    }

    #[test]
    fn the_last_command_line_from_the_marks() {
        let mut h = Harness::new(PathStyle::Posix, 10, 5, 100);
        // `B` before trailing blanks, a line that wraps, and `C` on the next row.
        h.feed(
            b"\x1b]133;A\x07$ \x1b]133;B\x07  ls -la /tmp  \r\n\x1b]133;C\x07x\r\n\x1b]133;D;0\x07",
        );
        assert!(matches!(
            h.marks.lock().last_command_line(&h.term),
            Some(LineSource::Span(..))
        ));
        assert_eq!(last_line(&h).as_deref(), Some("ls -la /tmp"));
        // A newer prompt that hasn't run anything doesn't count.
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(last_line(&h).as_deref(), Some("ls -la /tmp"));
        // A command with no `B` and no reported line (fish without the
        // script's `E`) has no line, and the older one isn't taken instead.
        h.feed(b"pwd\r\n\x1b]133;C\x07/\r\n\x1b]133;D;0\x07");
        h.feed(b"\x1b]133;A\x07$ cat\r\n\x1b]133;C\x07");
        assert_eq!(last_line(&h).as_deref(), Some("pwd"));
        // Nothing typed between the marks is no line.
        h.feed(
            b"\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07   \r\n\x1b]133;C\x07\x1b]133;D;0\x07",
        );
        assert_eq!(last_line(&h), None);
    }

    #[test]
    fn no_last_command_line_without_marks_or_once_they_scrolled_away() {
        let mut h = Harness::new(PathStyle::Posix, 20, 5, 3);
        assert_eq!(last_line(&h), None, "no commands");
        h.command("seq", 1, 0);
        assert_eq!(last_line(&h).as_deref(), Some("seq"));
        // A line that wraps over four rows: its command is kept while any
        // of its marks is in the 8-line grid, but once `B` has scrolled
        // away, so has the start of the line.
        h.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        h.feed("x".repeat(60).as_bytes());
        h.feed(b"\r\n\x1b]133;C\x07");
        let mut scrolled = 0;
        loop {
            h.feed(b"\r\n");
            scrolled += 1;
            let marks = h.marks.lock();
            let top = h.term.grid().topmost_line().0 as i64;
            let command = marks
                .commands()
                .back()
                .expect("the command is kept for its `C`");
            if marks.line(command.input.unwrap()) < top {
                assert!(command.output.is_some_and(|p| marks.line(p) >= top));
                break;
            }
            assert_eq!(
                marks
                    .last_command_line(&h.term)
                    .and_then(|s| s.text(&h.term)),
                Some("x".repeat(60))
            );
            assert!(scrolled < 20, "`B` never left the grid");
        }
        assert_eq!(h.marks.lock().last_command_line(&h.term), None);
        // And the earlier command, still listed or not, isn't taken instead.
        assert_eq!(last_line(&h), None);
        // Once everything has scrolled away, there is no command at all.
        for i in 0..12 {
            h.feed(format!("{i}\r\n").as_bytes());
        }
        assert!(h.marks.lock().commands().is_empty());
        assert_eq!(last_line(&h), None);
    }
}
