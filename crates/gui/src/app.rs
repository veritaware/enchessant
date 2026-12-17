//! The main window: the board on the left, the game on the right.

use std::{ffi::OsString, path::PathBuf};

use enchessant_core::{
    book,
    classify::MoveClass,
    engine::Event,
    game::{Game, Ply, Session},
    pgn::parse_pgn,
    shakmaty::{Color, Position},
    store::Store,
};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::analysis::{Analysis, BAR_WIDTH};
use crate::assets;
use crate::board::{BoardState, Flipped, GUTTER, MoveMade};
use crate::review::GameReview;

actions!(enchessant, [First, Previous, Next, Last]);

const CONTEXT: &str = "MainView";
const PADDING: Pixels = px(16.);
const PANEL_WIDTH: Pixels = px(300.);
/// Height taken by everything that is not the board.
const CHROME_HEIGHT: Pixels = px(130.);

/// Keys for stepping through a game. They do not apply while typing.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("home", First, Some(CONTEXT)),
        KeyBinding::new("left", Previous, Some(CONTEXT)),
        KeyBinding::new("right", Next, Some(CONTEXT)),
        KeyBinding::new("end", Last, Some(CONTEXT)),
    ]);
}

pub struct MainView {
    fen_input: Entity<InputState>,
    board: Entity<BoardState>,
    /// The games of the imported file, if there is one.
    games: Vec<Game>,
    selected: usize,
    session: Session,
    analysis: Analysis,
    engine_path: Option<PathBuf>,
    review: GameReview,
    store: Option<Store>,
    error: Option<SharedString>,
    focus: FocusHandle,
    move_list: UniformListScrollHandle,
    _subscriptions: [Subscription; 3],
}

impl MainView {
    pub fn new(
        argument: Option<OsString>,
        engine: Option<PathBuf>,
        store: Option<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fen_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Paste a FEN string and press Enter")
        });
        let board = cx.new(|_| BoardState::default());
        let on_enter = cx.subscribe_in(
            &fen_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.load_fen(window, cx);
                }
            },
        );
        let on_move = cx.subscribe_in(&board, window, |this, _, MoveMade(mv), window, cx| {
            this.session.play(*mv);
            this.refresh(window, cx);
        });
        // The evaluation bar follows the board's orientation.
        let on_flip = cx.subscribe(&board, |_, _, _: &Flipped, cx| cx.notify());
        let analysis = Analysis::new(engine.clone(), window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let mut view = Self {
            fen_input,
            board,
            games: Vec::new(),
            selected: 0,
            session: Session::default(),
            analysis,
            engine_path: engine,
            review: GameReview::default(),
            store,
            error: None,
            focus,
            move_list: UniformListScrollHandle::new(),
            _subscriptions: [on_enter, on_move, on_flip],
        };
        view.refresh(window, cx);
        match argument {
            Some(argument) if PathBuf::from(&argument).is_file() => {
                view.open_file(argument.into(), window, cx)
            }
            Some(argument) => {
                let fen = argument.to_string_lossy().into_owned();
                view.fen_input
                    .update(cx, |input, cx| input.set_value(fen, window, cx));
                view.load_fen(window, cx);
            }
            None => {}
        }
        view
    }

    /// Brings the board, the input box and the move list up to the session.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let position = self.session.position().clone();
        let fen = enchessant_core::to_fen(&position);
        let last_move = self.session.last_ply().and_then(Ply::squares);
        self.board
            .update(cx, |board, cx| board.show(position, last_move, cx));
        self.fen_input
            .update(cx, |input, cx| input.set_value(fen, window, cx));
        if let Some(index) = self.session.cursor().checked_sub(1) {
            let (row, _) = self.cell(index);
            self.move_list.scroll_to_item(row, ScrollStrategy::Nearest);
        } else {
            self.move_list.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.error = None;
        self.analysis.follow(&self.session);
        cx.notify();
    }

    /// Evaluates every position of the game, with live analysis paused.
    pub fn start_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.engine_path.clone() else {
            return;
        };
        let engaged =
            self.review
                .start(&path, self.session.game(), self.store.as_ref(), window, cx);
        self.analysis.suspend(engaged, &self.session);
        cx.notify();
    }

    pub fn cancel_review(&mut self, cx: &mut Context<Self>) {
        self.end_review(Some("Analysis cancelled".into()), cx);
    }

    /// Ends any review and lets live analysis carry on.
    fn end_review(&mut self, outcome: Option<SharedString>, cx: &mut Context<Self>) {
        match outcome {
            Some(_) => self.review.stop(outcome),
            None => self.review.forget(),
        }
        self.analysis.suspend(false, &self.session);
        cx.notify();
    }

    pub fn review_event(&mut self, event: Event, cx: &mut Context<Self>) {
        // `GameReview` records how it ended; live analysis can then resume.
        if self.review.receive(event, self.store.as_ref()) {
            self.analysis.suspend(false, &self.session);
        }
        cx.notify();
    }

    pub fn analysis_mut(&mut self) -> &mut Analysis {
        &mut self.analysis
    }

    pub fn analysis_and_session(&mut self) -> (&mut Analysis, &Session) {
        (&mut self.analysis, &self.session)
    }

    fn navigate(
        &mut self,
        step: impl FnOnce(&mut Session),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        step(&mut self.session);
        self.refresh(window, cx);
    }

    fn fail(&mut self, error: impl ToString, cx: &mut Context<Self>) {
        self.error = Some(error.to_string().into());
        cx.notify();
    }

    /// Starts a new game from the position in the input box.
    fn load_fen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.fen_input.read(cx).value();
        match enchessant_core::parse_fen(&fen) {
            Ok(position) => {
                self.end_review(None, cx);
                self.games.clear();
                self.session = Session::new(Game::from_position(position));
                self.refresh(window, cx);
            }
            Err(error) => self.fail(error, cx),
        }
    }

    /// Replaces what is shown with the games in `pgn`, keeping it if there are none.
    fn import(&mut self, pgn: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let mut games = Vec::new();
        let mut errors = Vec::new();
        for result in parse_pgn(pgn) {
            match result {
                Ok(game) => games.push(game),
                Err(error) => errors.push(error),
            }
        }
        let message = errors.first().map(|first| match games.len() {
            0 => format!("Could not read the game: {first}"),
            _ => format!("Skipped {} unreadable game(s): {first}", errors.len()),
        });
        if games.is_empty() {
            return self.fail(
                message.unwrap_or_else(|| "No games found in that PGN".into()),
                cx,
            );
        }
        if let Some(store) = &self.store {
            for game in &games {
                // Not being able to remember a game is not worth interrupting for.
                store.save_game(game).ok();
            }
        }
        self.games = games;
        self.select(0, window, cx);
        if let Some(message) = message {
            self.fail(message, cx);
        }
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(game) = self.games.get(index).cloned() {
            self.end_review(None, cx);
            self.selected = index;
            self.session = Session::new(game);
            self.refresh(window, cx);
            // So that the arrow keys work straight away.
            self.focus.focus(window, cx);
        }
    }

    fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match std::fs::read(&path) {
            Ok(pgn) => self.import(&pgn, window, cx),
            Err(error) => self.fail(format!("{}: {error}", path.display()), cx),
        }
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = paths.await;
            this.update_in(cx, |this, window, cx| match chosen {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        this.open_file(path, window, cx);
                    }
                }
                // Cancelled.
                Ok(Ok(None)) | Err(_) => {}
                Ok(Err(error)) => this.fail(format!("Could not open a file dialog: {error}"), cx),
            })
        })
        .detach();
    }

    fn paste_pgn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match cx.read_from_clipboard().and_then(|item| item.text()) {
            Some(text) => self.import(text.as_bytes(), window, cx),
            None => self.fail("The clipboard holds no text", cx),
        }
    }

    /// Where the half-move at `index` sits in the list: its row, and whether it
    /// is Black's.
    fn cell(&self, index: usize) -> (usize, bool) {
        let game = self.session.game();
        let offset = usize::from(game.start.turn() == Color::Black) + index;
        (offset / 2, offset % 2 == 1)
    }

    /// The class of the move that led to the position on the board.
    fn current_class(&self) -> Option<MoveClass> {
        // Side lines are not analysed.
        if !self.session.side_line().is_empty() {
            return None;
        }
        self.review.class_of(self.session.cursor().checked_sub(1)?)
    }

    fn render_row(&self, row: usize, cx: &mut Context<Self>) -> Div {
        let game = self.session.game();
        let lead = usize::from(game.start.turn() == Color::Black);
        let number = game.start.fullmoves().get() + row as u32;

        div()
            .h_flex()
            .w_full()
            .gap_1()
            .child(
                div()
                    .w(px(40.))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{number}.")),
            )
            .children((0..2).map(|column| {
                let index = (row * 2 + column).checked_sub(lead);
                let cell = div().flex_1();
                let Some((index, ply)) = index.and_then(|i| Some((i, game.plies.get(i)?))) else {
                    return cell.into_any_element();
                };
                let current =
                    self.session.side_line().is_empty() && self.session.cursor() == index + 1;
                cell.id(("ply", index))
                    .debug_selector(|| format!("ply-{index}"))
                    .px_2()
                    .py_1()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .when(current, |this| this.bg(cx.theme().secondary_active))
                    .hover(|style| style.bg(cx.theme().secondary_hover))
                    .h_flex()
                    .justify_between()
                    .child(
                        div()
                            .h_flex()
                            .gap_1()
                            .children(self.review.class_of(index).map(|class| {
                                div()
                                    .debug_selector(|| format!("class-{index}"))
                                    .size(px(16.))
                                    .child(img(assets::move_icon(class)).size_full())
                            }))
                            .child(ply.san.to_string()),
                    )
                    .children(self.review.score_after(index + 1).map(|score| {
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(score.to_string())
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(|session| session.go_to(index + 1), window, cx);
                    }))
                    .into_any_element()
            }))
    }

    /// The side line written out, as in "Side line: 3… Nf6 4. d3".
    fn side_line_text(&self) -> Option<String> {
        let branch = self.session.cursor();
        let words: Vec<String> = self
            .session
            .side_line()
            .iter()
            .enumerate()
            .map(|(i, ply)| {
                let (number, color) = self.session.game().move_number(branch + i);
                match color {
                    Color::White => format!("{number}. {}", ply.san),
                    Color::Black if i == 0 => format!("{number}… {}", ply.san),
                    Color::Black => ply.san.to_string(),
                }
            })
            .collect();
        (!words.is_empty()).then(|| format!("Side line: {}", words.join(" ")))
    }

    fn render_panel(&self, cx: &mut Context<Self>) -> Div {
        let headers = &self.session.game().headers;
        let player = |name: &Option<String>, elo: &Option<String>, fallback: &str| {
            let name = name.as_deref().unwrap_or(fallback);
            match elo {
                Some(elo) => format!("{name} ({elo})"),
                None => name.to_owned(),
            }
        };
        let details = [&headers.result, &headers.event, &headers.date]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let rows = match self.session.game().plies.len() {
            0 => 0,
            count => self.cell(count - 1).0 + 1,
        };
        let opening = book::opening_of(self.session.positions().rev());
        let analysis = self.analysis.render_lines(&self.session, cx);
        let can_review = self.engine_path.is_some() && !self.session.game().plies.is_empty();
        let review = self.review.render(can_review, cx);
        let step = |id: &'static str, label: &'static str, step: fn(&mut Session)| {
            Button::new(id)
                .label(label)
                .flex_1()
                .on_click(cx.listener(move |this, _, window, cx| this.navigate(step, window, cx)))
        };
        let count = self.games.len();
        let selected = self.selected;

        div()
            .v_flex()
            .flex_none()
            .w(PANEL_WIDTH)
            .h_full()
            .gap_2()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .child(
                        Button::new("open").label("Open PGN…").flex_1().on_click(
                            cx.listener(|this, _, window, cx| this.pick_file(window, cx)),
                        ),
                    )
                    .child(
                        Button::new("paste").label("Paste PGN").flex_1().on_click(
                            cx.listener(|this, _, window, cx| this.paste_pgn(window, cx)),
                        ),
                    ),
            )
            .when(count > 1, |this| {
                this.child(
                    div()
                        .h_flex()
                        .gap_2()
                        .justify_between()
                        .child(
                            Button::new("previous-game")
                                .label("‹")
                                .disabled(selected == 0)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select(selected.saturating_sub(1), window, cx)
                                })),
                        )
                        .child(format!("Game {} of {count}", selected + 1))
                        .child(
                            Button::new("next-game")
                                .label("›")
                                .disabled(selected + 1 >= count)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select(selected + 1, window, cx)
                                })),
                        ),
                )
            })
            .child(div().child(player(&headers.white, &headers.white_elo, "White")))
            .child(div().child(player(&headers.black, &headers.black_elo, "Black")))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(details),
            )
            .children(opening.map(|opening| {
                div()
                    .debug_selector(|| "opening".into())
                    .text_sm()
                    .child(format!("{} · {}", opening.eco, opening.name))
            }))
            .child(analysis)
            .child(review)
            .child(
                div().flex_1().min_h_0().child(
                    uniform_list(
                        "moves",
                        rows,
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range.map(|row| this.render_row(row, cx)).collect()
                        }),
                    )
                    .track_scroll(&self.move_list)
                    .size_full(),
                ),
            )
            .children(
                self.side_line_text()
                    .map(|text| div().text_sm().text_color(cx.theme().info).child(text)),
            )
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .child(step("first", "«", |session| session.go_to(0)))
                    .child(step("back", "‹", Session::back))
                    .child(step("forward", "›", Session::forward))
                    .child(step("last", "»", |session| session.go_to(usize::MAX))),
            )
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let available = (viewport.width - PADDING * 3. - PANEL_WIDTH - GUTTER - BAR_WIDTH * 2.)
            .min(viewport.height - CHROME_HEIGHT - GUTTER);
        // Whole pixels per square, so no seams appear between squares.
        let board_size = px((f32::from(available) / 8.).floor().max(24.) * 8.);
        let class = self.current_class();
        self.board.update(cx, |board, _| {
            board.size = board_size;
            board.class = class;
        });

        let position = self.session.position();
        let status: SharedString = match &self.error {
            Some(error) => error.clone(),
            None if position.is_checkmate() => "Checkmate".into(),
            None if position.is_stalemate() => "Stalemate".into(),
            None if position.turn() == Color::White => "White to move".into(),
            None => "Black to move".into(),
        };

        let left = div()
            .v_flex()
            .flex_1()
            .h_full()
            .gap_3()
            .items_center()
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap(BAR_WIDTH)
                    .child(self.analysis.render_bar(
                        self.session.position(),
                        self.board.read(cx).orientation(),
                        board_size,
                    ))
                    .child(self.board.clone()),
            )
            .child(
                div()
                    .h_flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.fen_input)))
                    .child(
                        Button::new("load")
                            .primary()
                            .label("Load")
                            .on_click(cx.listener(|this, _, window, cx| this.load_fen(window, cx))),
                    )
                    .child(Button::new("flip").label("Flip").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.board.update(cx, |board, cx| board.flip(cx));
                        },
                    ))),
            )
            .child(
                div()
                    .text_sm()
                    .when(self.error.is_some(), |this| {
                        this.text_color(cx.theme().danger)
                    })
                    .child(status),
            );

        div()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &First, window, cx| {
                this.navigate(|session| session.go_to(0), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Previous, window, cx| {
                this.navigate(Session::back, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Next, window, cx| {
                    this.navigate(Session::forward, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Last, window, cx| {
                this.navigate(|session| session.go_to(usize::MAX), window, cx)
            }))
            .h_flex()
            .items_start()
            .size_full()
            .p(PADDING)
            .gap(PADDING)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(left)
            .child(self.render_panel(cx))
    }
}

#[cfg(test)]
mod tests {
    // No glob imports from GPUI: its `test` macro would shadow the built-in one.
    use super::{MainView, bind_keys};
    use enchessant_core::classify::MoveClass;
    use enchessant_core::shakmaty::Square::*;
    use gpui_kit::component::Root;
    use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};

    const PGN: &[u8] =
        b"[White \"Alice\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n\n[White \"Bob\"]\n\n1. d4 *\n";

    fn open_window(cx: &mut TestAppContext) -> (Entity<MainView>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
        });
        let mut view = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let main = cx.new(|cx| MainView::new(None, None, None, window, cx));
            view = Some(main.clone());
            Root::new(main, window, cx)
        });
        cx.simulate_resize(size(px(1060.), px(820.)));
        (view.expect("view was built"), cx)
    }

    fn import(view: &Entity<MainView>, pgn: &[u8], cx: &mut VisualTestContext) {
        cx.update(|window, cx| view.update(cx, |view, cx| view.import(pgn, window, cx)));
        cx.run_until_parked();
    }

    fn fen_box(view: &Entity<MainView>, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |view, cx| view.fen_input.read(cx).value().to_string())
    }

    #[gpui::test]
    fn arrow_keys_step_through_an_imported_game(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        import(&view, PGN, cx);
        view.read_with(cx, |view, _| assert_eq!(view.session.cursor(), 0));

        cx.simulate_keystrokes("right right right left");
        view.read_with(cx, |view, _| assert_eq!(view.session.cursor(), 2));
        assert!(fen_box(&view, cx).starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/"));

        cx.simulate_keystrokes("end");
        view.read_with(cx, |view, _| assert_eq!(view.session.cursor(), 4));
        cx.simulate_keystrokes("home");
        view.read_with(cx, |view, _| assert_eq!(view.session.cursor(), 0));
    }

    #[gpui::test]
    fn clicking_a_move_jumps_to_it(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        import(&view, PGN, cx);
        let ply = cx.debug_bounds("ply-2").expect("move is listed");
        cx.simulate_click(ply.center(), Modifiers::default());
        view.read_with(cx, |view, _| assert_eq!(view.session.cursor(), 3));
    }

    #[gpui::test]
    fn a_different_move_on_the_board_starts_a_side_line(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        import(&view, PGN, cx);
        view.update(cx, |view, cx| {
            let position = view.session.position().clone();
            let mv = enchessant_core::moves::find_move(&position, C2, C4).unwrap();
            view.board
                .update(cx, |_, cx| cx.emit(crate::board::MoveMade(mv)));
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert_eq!(view.side_line_text().as_deref(), Some("Side line: 1. c4"));
            assert_eq!(view.session.game().plies.len(), 4);
        });
    }

    #[gpui::test]
    fn switching_games_and_rejecting_bad_input(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        import(&view, PGN, cx);
        cx.update(|window, cx| view.update(cx, |view, cx| view.select(1, window, cx)));
        import(&view, b"this is not a game", cx);
        view.read_with(cx, |view, _| {
            assert_eq!(view.session.game().headers.white.as_deref(), Some("Bob"));
            assert!(view.error.is_some());
        });
    }

    #[gpui::test]
    fn the_opening_is_shown_once_one_is_reached(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx);
        import(&view, PGN, cx);
        assert!(cx.debug_bounds("opening").is_none());
        cx.simulate_keystrokes("end");
        assert!(cx.debug_bounds("opening").is_some());
    }

    /// Needs a real engine, so it is skipped where none has been built.
    #[gpui::test]
    fn analysing_a_game_fills_the_cache(cx: &mut TestAppContext) {
        use enchessant_core::{engine::Engine, store::Store};
        let path = Engine::locate();
        if !path.is_file() {
            eprintln!("skipped: no engine at {}", path.display());
            return;
        }
        // The engine reports from a thread of its own.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
        });
        let mut view = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let store = Store::in_memory().ok();
            let main = cx.new(|cx| MainView::new(None, Some(path), store, window, cx));
            view = Some(main.clone());
            Root::new(main, window, cx)
        });
        let view = view.expect("view was built");
        // The last position is a checkmate, which needs no engine.
        import(&view, b"1. f3 e5 2. g4 Qh4# 0-1", cx);

        for _ in 0..2 {
            cx.update(|window, cx| view.update(cx, |view, cx| view.start_review(window, cx)));
            for _ in 0..600 {
                cx.run_until_parked();
                if !view.read_with(cx, |view, _| view.review.running()) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            view.read_with(cx, |view, _| {
                assert!(!view.review.running(), "the review did not finish");
                let store = view.store.as_ref().unwrap();
                for count in 0..4 {
                    let position = view.session.game().position_after(count);
                    assert!(
                        store.eval(position, 1).unwrap().is_some(),
                        "position {count}"
                    );
                }
                assert!((0..4).all(|index| view.review.class_of(index).is_some()));
                assert_eq!(view.review.class_of(2), Some(MoveClass::Blunder));
            });
        }
        cx.simulate_keystrokes("end");
        assert!(cx.debug_bounds("class-2").is_some());
        view.read_with(cx, |view, cx| {
            assert!(view.current_class().is_some());
            assert_eq!(view.board.read(cx).class, view.current_class());
        });
    }
}
