//! Evaluating every position of the game on the board, in the background.

use std::path::Path;

use enchessant_core::{
    classify::{MoveClass, classify_game},
    engine::{Config, Engine, Event, Line, Score},
    game::Game,
    review::{Eval, Review},
    shakmaty::Move,
    store::Store,
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::MainView;

/// How deep to search each position. Deep enough to judge moves by, shallow
/// enough that a game takes minutes.
pub const DEPTH: u32 = 20;

/// A review under way. Dropping it stops the engine.
struct Run {
    engine: Engine,
    review: Review,
    game: Game,
    moves: Vec<Move>,
    /// The request being searched, and which position it is for.
    current: Option<(u64, usize)>,
    latest: Vec<Line>,
    _listener: Task<()>,
}

#[derive(Default)]
pub struct GameReview {
    run: Option<Run>,
    /// What the last review ended with, to show when none is running.
    outcome: Option<SharedString>,
    /// What the last review found, by position.
    evals: Vec<Option<Eval>>,
    /// The classes of the moves, by half-move, as far as they are known.
    classes: Vec<Option<MoveClass>>,
}

impl GameReview {
    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    /// Stops any review, saying why it ended.
    /// What was evaluated so far is kept.
    pub fn stop(&mut self, outcome: Option<SharedString>) {
        if let Some(run) = self.run.take() {
            self.evals = run.review.evals().to_vec();
        }
        self.outcome = outcome;
    }

    /// Forgets the results, as when the game they belong to is gone.
    pub fn forget(&mut self) {
        self.stop(None);
        self.evals.clear();
        self.classes.clear();
    }

    /// The score of the position after `count` half-moves, from White's side.
    pub fn score_after(&self, count: usize) -> Option<Score> {
        let evals = match &self.run {
            Some(run) => run.review.evals(),
            None => &self.evals,
        };
        evals.get(count)?.as_ref().map(|eval| eval.line.score)
    }

    /// The class of the half-move at `index`.
    pub fn class_of(&self, index: usize) -> Option<MoveClass> {
        self.classes.get(index).copied().flatten()
    }

    /// Starts reviewing `game`, which is a single pass over every position.
    /// Evaluations in `store` are reused. Returns whether the engine is wanted,
    /// that is, whether anything is left to evaluate.
    pub fn start(
        &mut self,
        engine_path: &Path,
        game: &Game,
        store: Option<&Store>,
        window: &mut Window,
        cx: &mut Context<MainView>,
    ) -> bool {
        self.stop(None);
        let review = Review::new(game, |position| {
            store.and_then(|store| store.eval(position, DEPTH).ok().flatten())
        });
        self.classes = classify_game(game, review.evals());
        let (done, total) = review.progress();
        if done == total {
            self.evals = review.evals().to_vec();
            self.outcome = Some(format!("Game analysed ({total} positions)").into());
            return false;
        }

        let (sender, mut events) = mpsc::unbounded();
        let started = Engine::start_with(engine_path, Config::review(DEPTH), move |event| {
            sender.unbounded_send(event).ok();
        });
        let engine = match started {
            Ok(engine) => engine,
            Err(error) => {
                self.outcome = Some(format!("Could not start the engine: {error}").into());
                return false;
            }
        };
        let listener = cx.spawn_in(window, async move |view, cx| {
            while let Some(event) = events.next().await {
                let updated = view.update_in(cx, |view, _, cx| view.review_event(event, cx));
                if updated.is_err() {
                    break;
                }
            }
        });
        let mut run = Run {
            engine,
            review,
            game: game.clone(),
            moves: game.plies.iter().map(|ply| ply.mv).collect(),
            current: None,
            latest: Vec::new(),
            _listener: listener,
        };
        run.advance();
        self.run = Some(run);
        true
    }

    /// Handles an engine event. Returns true once the review has ended.
    pub fn receive(&mut self, event: Event, store: Option<&Store>) -> bool {
        let Some(run) = self.run.as_mut() else {
            return false;
        };
        match event {
            Event::Analysis { id, lines } => {
                if run.current.is_some_and(|(current, _)| current == id) {
                    run.latest = lines;
                }
                false
            }
            Event::Finished { id } => {
                let Some((_, index)) = run.current.filter(|&(current, _)| current == id) else {
                    return false;
                };
                let mut lines = std::mem::take(&mut run.latest).into_iter();
                let Some(mut line) = lines.next() else {
                    self.stop(Some("The engine gave no evaluation".into()));
                    return true;
                };
                // The search ran to the depth asked for, even if the engine's
                // last report was of a shallower one, as when it saw a mate.
                line.depth = line.depth.max(DEPTH);
                let eval = Eval {
                    line,
                    second: lines.next().map(|line| line.score),
                };
                if let Some(store) = store {
                    // The review is still useful without the cache.
                    store.save_eval(run.game.position_after(index), &eval).ok();
                }
                run.review.record(index, eval);
                self.classes = classify_game(&run.game, run.review.evals());
                if run.advance() {
                    false
                } else {
                    let total = run.review.progress().1;
                    self.stop(Some(format!("Game analysed ({total} positions)").into()));
                    true
                }
            }
            Event::Died => {
                self.stop(Some("The engine stopped unexpectedly".into()));
                true
            }
        }
    }

    pub fn render(&self, can_start: bool, cx: &mut Context<MainView>) -> Div {
        let muted = cx.theme().muted_foreground;
        let running = self.running();
        let (done, total) = self
            .run
            .as_ref()
            .map_or((0, 1), |run| run.review.progress());
        let label: SharedString = match (&self.run, &self.outcome) {
            (Some(_), _) => format!("Analysing the game… {done} / {total}").into(),
            (None, Some(outcome)) => outcome.clone(),
            (None, None) => "".into(),
        };
        div()
            .v_flex()
            .gap_1()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .justify_between()
                    .child(div().text_sm().text_color(muted).child(label))
                    .child(if running {
                        Button::new("review")
                            .label("Cancel")
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_review(cx)))
                    } else {
                        Button::new("review")
                            .label("Analyse game")
                            .disabled(!can_start)
                            .on_click(
                                cx.listener(|view, _, window, cx| view.start_review(window, cx)),
                            )
                    }),
            )
            .when(running, |this| {
                this.child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(cx.theme().secondary)
                        .child(
                            div()
                                .h_full()
                                .w(relative(done as f32 / total as f32))
                                .rounded_full()
                                .bg(cx.theme().primary),
                        ),
                )
            })
    }
}

impl Run {
    /// Starts on the next position. Returns false when there is none.
    fn advance(&mut self) -> bool {
        self.latest.clear();
        let Some(index) = self.review.take_next() else {
            self.current = None;
            return false;
        };
        let id = self.engine.analyse(&self.game.start, &self.moves[..index]);
        self.current = Some((id, index));
        true
    }
}
