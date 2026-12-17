//! Decides what to tell the engine, and which of its output is still wanted.
//! Kept apart from the process so that it can be tested without one.

use shakmaty::Color;

use super::uci::{Line, parse_info};

/// A position to analyse.
#[derive(Debug, Clone)]
pub(super) struct Request {
    pub id: u64,
    /// The `position` command.
    pub position: String,
    pub turn: Color,
    /// False when the game is over and there is nothing to search.
    pub has_moves: bool,
}

/// What a search that has run its course tells the caller.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Output {
    pub commands: Vec<String>,
    /// The lines changed: the request they belong to, and the lines.
    pub analysis: Option<(u64, Vec<Line>)>,
    /// The search for this request ran to its depth, rather than being stopped.
    pub finished: Option<u64>,
}

pub(super) struct Search {
    /// How deep to look before resting, so an idle board does not keep the
    /// processor busy for ever.
    depth: u32,
    running: Option<Request>,
    /// Waiting for the running search to stop.
    next: Option<Request>,
    stopping: bool,
    lines: Vec<Line>,
}

impl Search {
    pub fn new(depth: u32) -> Self {
        Self {
            depth,
            running: None,
            next: None,
            stopping: false,
            lines: Vec::new(),
        }
    }

    /// Returns the commands to send.
    pub fn request(&mut self, request: Request) -> Vec<String> {
        if self.running.is_none() {
            return self.start(request);
        }
        self.next = Some(request);
        self.stop()
    }

    pub fn stop(&mut self) -> Vec<String> {
        if self.running.is_none() || self.stopping {
            return Vec::new();
        }
        self.stopping = true;
        vec!["stop".into()]
    }

    /// Stops and forgets anything queued.
    pub fn cancel(&mut self) -> Vec<String> {
        self.next = None;
        self.stop()
    }

    /// Handles a line of engine output.
    pub fn output(&mut self, text: &str) -> Output {
        if text.starts_with("bestmove") {
            let finished = self
                .running
                .take()
                .filter(|_| !self.stopping)
                .map(|request| request.id);
            self.stopping = false;
            let commands = match self.next.take() {
                Some(request) => self.start(request),
                None => Vec::new(),
            };
            return Output {
                commands,
                finished,
                ..Output::default()
            };
        }
        let Some(request) = self.running.as_ref().filter(|_| !self.stopping) else {
            return Output::default();
        };
        let Some(line) = parse_info(text, request.turn) else {
            return Output::default();
        };
        match self.lines.binary_search_by_key(&line.rank, |l| l.rank) {
            Ok(index) => self.lines[index] = line,
            Err(index) => self.lines.insert(index, line),
        }
        Output {
            analysis: Some((request.id, self.lines.clone())),
            ..Output::default()
        }
    }

    fn start(&mut self, request: Request) -> Vec<String> {
        self.lines.clear();
        if !request.has_moves {
            return Vec::new();
        }
        let commands = vec![request.position.clone(), format!("go depth {}", self.depth)];
        self.running = Some(request);
        commands
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "info depth 5 score cp 10 pv e2e4";

    fn request(id: u64) -> Request {
        Request {
            id,
            position: format!("position {id}"),
            turn: Color::White,
            has_moves: true,
        }
    }

    #[test]
    fn output_of_a_stopped_search_is_ignored() {
        let mut search = Search::new(30);
        assert_eq!(search.request(request(1)), ["position 1", "go depth 30"]);
        assert_eq!(search.output(INFO).analysis.unwrap().0, 1);

        assert_eq!(search.request(request(2)), ["stop"]);
        assert_eq!(search.request(request(3)), Vec::<String>::new());
        assert_eq!(search.output(INFO), Output::default());

        // Only the latest request is started.
        let stopped = search.output("bestmove e2e4");
        assert_eq!(stopped.commands, ["position 3", "go depth 30"]);
        assert_eq!(stopped.finished, None);
        assert_eq!(search.output(INFO).analysis.unwrap().0, 3);
    }

    #[test]
    fn a_search_that_runs_its_course_is_finished() {
        let mut search = Search::new(30);
        search.request(request(7));
        search.output(INFO);
        assert_eq!(search.output("bestmove e2e4").finished, Some(7));
    }

    #[test]
    fn a_finished_game_is_not_searched() {
        let mut search = Search::new(30);
        let over = Request {
            has_moves: false,
            ..request(1)
        };
        assert!(search.request(over).is_empty());
    }

    #[test]
    fn a_search_that_ends_by_itself_needs_no_stop() {
        let mut search = Search::new(30);
        search.request(request(1));
        search.output("bestmove e2e4");
        assert_eq!(search.request(request(2)), ["position 2", "go depth 30"]);
    }
}
