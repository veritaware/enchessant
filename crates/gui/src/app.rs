//! The main window.

use enchessant_core::shakmaty::{Color, Position};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::board::{BoardChanged, BoardState, GUTTER};

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const PADDING: Pixels = px(16.);
/// Height taken by everything that is not the board.
const CHROME_HEIGHT: Pixels = px(130.);

pub struct MainView {
    fen_input: Entity<InputState>,
    board: Entity<BoardState>,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl MainView {
    pub fn new(fen: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fen_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Paste a FEN string and press Enter")
                .default_value(fen)
        });
        let on_enter = cx.subscribe(&fen_input, |this, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.load_fen(cx);
            }
        });
        let board = cx.new(|_| BoardState::default());
        // Keep the input box showing the position on the board.
        let on_move = cx.subscribe_in(
            &board,
            window,
            |this, board, _: &BoardChanged, window, cx| {
                let fen = enchessant_core::to_fen(board.read(cx).position());
                this.fen_input
                    .update(cx, |input, cx| input.set_value(fen, window, cx));
                this.error = None;
                cx.notify();
            },
        );

        let mut view = Self {
            fen_input,
            board,
            error: None,
            _subscriptions: [on_enter, on_move],
        };
        view.load_fen(cx);
        view
    }

    /// Shows the position in the input box, keeping the old one if it is invalid.
    fn load_fen(&mut self, cx: &mut Context<Self>) {
        let fen = self.fen_input.read(cx).value();
        match enchessant_core::parse_fen(&fen) {
            Ok(position) => {
                self.board
                    .update(cx, |board, cx| board.set_position(position, cx));
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let available =
            (viewport.width - PADDING * 2. - GUTTER).min(viewport.height - CHROME_HEIGHT - GUTTER);
        // Whole pixels per square, so no seams appear between squares.
        let board_size = px((f32::from(available) / 8.).floor().max(24.) * 8.);

        self.board.update(cx, |board, _| board.size = board_size);
        let board = self.board.read(cx);
        let can_undo = board.can_undo();
        let position = board.position();

        let status: SharedString = match &self.error {
            Some(error) => error.clone(),
            None if position.is_checkmate() => "Checkmate".into(),
            None if position.is_stalemate() => "Stalemate".into(),
            None if position.turn() == Color::White => "White to move".into(),
            None => "Black to move".into(),
        };

        div()
            .v_flex()
            .size_full()
            .p(PADDING)
            .gap_3()
            .items_center()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.board.clone())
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
                            .on_click(cx.listener(|this, _, _, cx| this.load_fen(cx))),
                    )
                    .child(
                        Button::new("undo")
                            .label("Undo")
                            .disabled(!can_undo)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.board.update(cx, |board, cx| board.undo(cx));
                            })),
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
            )
    }
}
