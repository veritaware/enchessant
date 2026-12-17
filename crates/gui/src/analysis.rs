//! Live engine analysis of the position on the board.

use std::path::PathBuf;

use enchessant_core::{
    engine::{Engine, Event, LINES, Line, Score, describe_line},
    game::Session,
    shakmaty::{Chess, Color, Position},
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::*;

use crate::app::MainView;
use crate::theme;

pub const BAR_WIDTH: Pixels = px(12.);
/// Half-moves shown of each line.
const SHOWN_MOVES: usize = 10;

pub struct Analysis {
    engine: Option<Engine>,
    enabled: bool,
    /// Held back while a game is being analysed, which needs the processor.
    suspended: bool,
    /// The request whose results are wanted.
    id: u64,
    lines: Vec<Line>,
    /// White's share of the bar. Kept while a new search gets going.
    share: f32,
    problem: Option<SharedString>,
    _listener: Task<()>,
}

impl Analysis {
    /// Starts the engine at `path`, if one is given.
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let (sender, mut events) = mpsc::unbounded();
        let mut problem = None;
        let engine = path.and_then(|path| {
            Engine::start(&path, move |event| {
                sender.unbounded_send(event).ok();
            })
            .map_err(|error| {
                problem = Some(format!("Could not start {}: {error}", path.display()).into());
            })
            .ok()
        });
        let listener = cx.spawn_in(window, async move |view, cx| {
            while let Some(event) = events.next().await {
                let updated = view.update(cx, |view, cx| {
                    view.analysis_mut().receive(event);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        });

        Self {
            enabled: engine.is_some(),
            suspended: false,
            engine,
            id: 0,
            lines: Vec::new(),
            share: 0.5,
            problem,
            _listener: listener,
        }
    }

    /// Turns the search to the position now on the board.
    pub fn follow(&mut self, session: &Session) {
        self.lines.clear();
        let position = session.position();
        // The engine has nothing to say about a finished game.
        if position.is_checkmate() {
            self.share = position.turn().fold_wb(0.0, 1.0);
        } else if position.is_game_over() {
            self.share = 0.5;
        }
        if let Some(engine) = self
            .engine
            .as_mut()
            .filter(|_| self.enabled && !self.suspended)
        {
            self.id = engine.analyse(&session.game().start, &session.moves());
        }
    }

    fn receive(&mut self, event: Event) {
        match event {
            Event::Analysis { id, lines } if id == self.id && self.enabled && !self.suspended => {
                if let Some(best) = lines.first() {
                    self.share = best.score.white_share();
                }
                self.lines = lines;
            }
            Event::Analysis { .. } | Event::Finished { .. } => {}
            Event::Died => {
                self.engine = None;
                self.enabled = false;
                self.lines.clear();
                self.problem = Some("The engine stopped unexpectedly".into());
            }
        }
    }

    /// Stops searching, or goes on with the position now on the board.
    pub fn suspend(&mut self, suspended: bool, session: &Session) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        if suspended {
            self.lines.clear();
            if let Some(engine) = &self.engine {
                engine.cancel();
            }
        } else {
            self.follow(session);
        }
    }

    fn toggle(&mut self, session: &Session) {
        self.enabled = !self.enabled;
        if self.enabled {
            self.follow(session);
        } else {
            self.lines.clear();
            if let Some(engine) = &self.engine {
                engine.cancel();
            }
        }
    }

    /// A vertical bar filled from the side of the board White is on.
    pub fn render_bar(&self, position: &Chess, orientation: Color, height: Pixels) -> Div {
        let shown = self.enabled || position.is_game_over();
        let fill = div()
            .w_full()
            .h(relative(self.share))
            .bg(theme::white_side());
        let bar = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(BAR_WIDTH)
            .h(height)
            .bg(theme::black_side());
        let bar = match orientation {
            Color::White => bar.justify_end(),
            Color::Black => bar.justify_start(),
        };
        if shown {
            bar.child(fill)
        } else {
            bar.invisible()
        }
    }

    /// The evaluation and the best lines.
    pub fn render_lines(&self, session: &Session, cx: &mut Context<MainView>) -> Div {
        let position = session.position();
        let best: Option<Score> = self.lines.first().map(|line| line.score);
        let headline: SharedString = match (&self.problem, best) {
            (Some(problem), _) => problem.clone(),
            _ if self.engine.is_none() => "No engine".into(),
            _ if !self.enabled => "Analysis is off".into(),
            _ if self.suspended => "Paused while the game is analysed".into(),
            _ if position.is_game_over() => "Game over".into(),
            (None, Some(score)) => format!("{score}  ·  depth {}", self.lines[0].depth).into(),
            (None, None) => "Thinking…".into(),
        };
        let muted = cx.theme().muted_foreground;

        div()
            .v_flex()
            .gap_1()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .justify_between()
                    .child(div().font_weight(FontWeight::BOLD).child(headline))
                    .child(
                        Button::new("engine")
                            .label(if self.enabled { "Stop" } else { "Analyse" })
                            .disabled(self.engine.is_none())
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.toggle_analysis(cx);
                            })),
                    ),
            )
            // A fixed number of rows, so the move list below does not jump.
            .children((0..LINES as usize).map(|index| {
                let row = div().h(px(20.)).text_sm().truncate().text_color(muted);
                match self.lines.get(index) {
                    Some(line) => row.child(format!(
                        "{}  {}",
                        line.score,
                        describe_line(position, &line.moves, SHOWN_MOVES)
                    )),
                    None => row,
                }
            }))
    }
}

impl MainView {
    pub fn toggle_analysis(&mut self, cx: &mut Context<Self>) {
        let (analysis, session) = self.analysis_and_session();
        analysis.toggle(session);
        cx.notify();
    }
}
