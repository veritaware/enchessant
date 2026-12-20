//! A UCI engine running as a separate process.

mod score;
mod search;
mod uci;

use std::{
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
};

use shakmaty::{CastlingMode, Chess, Color, Move, Position, san::SanPlus, uci::UciMove};

pub use score::Score;
pub use uci::Line;

/// How many candidate lines live analysis asks for.
pub const LINES: u32 = 3;

/// How an engine is set up.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// How many candidate lines to ask for.
    pub lines: u32,
    /// How deep to search each position.
    pub depth: u32,
    /// Fewer than the machine has, so a second engine can run beside it.
    pub threads: usize,
}

impl Config {
    /// Leaves a core or more for the rest of the machine.
    fn default_threads() -> usize {
        thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
    }

    /// Open-ended live analysis of the board.
    pub fn live() -> Self {
        Self {
            lines: LINES,
            depth: 30,
            threads: Self::default_threads(),
        }
    }

    /// One search per position. The second line shows whether the best move
    /// was the only good one.
    pub fn review(depth: u32) -> Self {
        Self {
            lines: 2,
            depth,
            threads: Self::default_threads(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The best lines found so far for the request `id`, best first.
    Analysis { id: u64, lines: Vec<Line> },
    /// The search for request `id` ran to its depth; its last `Analysis` is
    /// the result. Not sent for a search that was replaced or cancelled.
    Finished { id: u64 },
    /// The engine exited without being asked to.
    Died,
}

enum Message {
    Analyse(search::Request),
    Cancel,
    Output(String),
    Closed,
    Quit,
}

pub struct Engine {
    messages: mpsc::Sender<Message>,
    last_id: u64,
    controller: Option<thread::JoinHandle<()>>,
}

impl Engine {
    /// Where to find Stockfish: `ENCHESSANT_STOCKFISH`, next to the
    /// application, or else on the `PATH`.
    pub fn locate() -> PathBuf {
        if let Some(path) = std::env::var_os("ENCHESSANT_STOCKFISH") {
            return path.into();
        }
        let name = format!("stockfish{}", std::env::consts::EXE_SUFFIX);
        let beside = std::env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name(&name));
        // Tests run from deeper in the target directory, so development
        // builds also look where the fetch script puts the engine.
        let fetched = cfg!(debug_assertions).then(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(option_env!("CARGO_TARGET_DIR").unwrap_or("target"))
                .join("debug")
                .join(&name)
        });
        beside
            .into_iter()
            .chain(fetched)
            .find(|path| path.is_file())
            .unwrap_or_else(|| name.into())
    }

    /// Starts the engine at `path`. `on_event` is called from another thread.
    pub fn start(path: &Path, on_event: impl Fn(Event) + Send + 'static) -> io::Result<Self> {
        Self::start_with(path, Config::live(), on_event)
    }

    pub fn start_with(
        path: &Path,
        config: Config,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> io::Result<Self> {
        let mut command = Command::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Keeps a console window from opening alongside the application.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = command.spawn()?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");

        let (messages, inbox) = mpsc::channel();
        let output = messages.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if output.send(Message::Output(line)).is_err() {
                    return;
                }
            }
            output.send(Message::Closed).ok();
        });
        let controller = thread::spawn(move || control(child, stdin, inbox, config, on_event));

        Ok(Self {
            messages,
            last_id: 0,
            controller: Some(controller),
        })
    }

    /// Analyses the position reached by playing `moves` from `start`, in place
    /// of any earlier request. The moves let the engine see repetitions.
    /// Returns the id that the resulting events carry.
    pub fn analyse(&mut self, start: &Chess, moves: &[Move]) -> u64 {
        self.last_id += 1;
        let request = request(self.last_id, start, moves);
        self.messages.send(Message::Analyse(request)).ok();
        self.last_id
    }

    pub fn cancel(&self) {
        self.messages.send(Message::Cancel).ok();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.messages.send(Message::Quit).ok();
        if let Some(controller) = self.controller.take() {
            controller.join().ok();
        }
    }
}

fn request(id: u64, start: &Chess, moves: &[Move]) -> search::Request {
    let mut position = start.clone();
    let mut command = format!("position fen {}", crate::to_fen(start));
    if !moves.is_empty() {
        command.push_str(" moves");
    }
    for &mv in moves {
        command.push(' ');
        command.push_str(&mv.to_uci(CastlingMode::Standard).to_string());
        position.play_unchecked(mv);
    }
    search::Request {
        id,
        position: command,
        turn: position.turn(),
        has_moves: !position.legal_moves().is_empty(),
    }
}

fn control(
    mut child: Child,
    mut stdin: ChildStdin,
    inbox: mpsc::Receiver<Message>,
    config: Config,
    on_event: impl Fn(Event),
) {
    let mut search = search::Search::new(config.depth);
    let mut commands = vec![
        "uci".to_owned(),
        format!("setoption name Threads value {}", config.threads),
        "setoption name Hash value 256".to_owned(),
        format!("setoption name MultiPV value {}", config.lines),
        "isready".to_owned(),
    ];
    loop {
        for command in commands.drain(..) {
            // A dead engine is reported when its output closes.
            writeln!(stdin, "{command}").ok();
        }
        match inbox.recv() {
            Ok(Message::Analyse(request)) => commands = search.request(request),
            Ok(Message::Cancel) => commands = search.cancel(),
            Ok(Message::Output(line)) => {
                let output = search.output(&line);
                commands = output.commands;
                if let Some((id, lines)) = output.analysis {
                    on_event(Event::Analysis { id, lines });
                }
                if let Some(id) = output.finished {
                    on_event(Event::Finished { id });
                }
            }
            Ok(Message::Closed) => {
                on_event(Event::Died);
                break;
            }
            Ok(Message::Quit) | Err(_) => {
                writeln!(stdin, "quit").ok();
                break;
            }
        }
    }
    drop(stdin);
    // An engine that ignores `quit` is not allowed to hold up closing.
    for _ in 0..50 {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }
    child.kill().ok();
    child.wait().ok();
}

/// Writes out a line of UCI moves with move numbers, as in "3… Nf6 4. d3",
/// showing at most `limit` half-moves.
pub fn describe_line(position: &Chess, moves: &[String], limit: usize) -> String {
    let mut position = position.clone();
    let mut words = Vec::new();
    for (index, text) in moves.iter().take(limit).enumerate() {
        let Some(mv) = text
            .parse::<UciMove>()
            .ok()
            .and_then(|uci| uci.to_move(&position).ok())
        else {
            break;
        };
        let number = position.fullmoves();
        let color = position.turn();
        let san = SanPlus::from_move_and_play_unchecked(&mut position, mv);
        words.push(match color {
            Color::White => format!("{number}. {san}"),
            Color::Black if index == 0 => format!("{number}… {san}"),
            Color::Black => san.to_string(),
        });
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn describes_a_line() {
        let moves = ["e2e4", "e7e5", "g1f3"].map(String::from);
        let text = describe_line(&Chess::default(), &moves, 10);
        assert_eq!(text, "1. e4 e5 2. Nf3");
    }

    /// Needs a real engine, so it is skipped where none has been fetched.
    #[test]
    fn finds_a_mate_with_the_real_engine() {
        let path = Engine::locate();
        let (sender, events) = mpsc::channel();
        let Ok(mut engine) = Engine::start(&path, move |event| {
            sender.send(event).ok();
        }) else {
            eprintln!("skipped: no engine at {}", path.display());
            return;
        };
        let start = crate::parse_fen("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
        // Replacing a running search must still deliver the new one.
        engine.analyse(&Chess::default(), &[]);
        let wanted = engine.analyse(&start, &[]);
        loop {
            match events.recv_timeout(Duration::from_secs(30)).unwrap() {
                Event::Analysis { id, lines } if id == wanted => {
                    if lines[0].score.to_string() == "M1" {
                        assert_eq!(lines[0].moves[0], "a1a8");
                        break;
                    }
                }
                Event::Analysis { .. } | Event::Finished { .. } => {}
                Event::Died => panic!("the engine died"),
            }
        }
    }
}
