//! The interactive board: drag pieces with the left button, draw an arrow with
//! the right one.

use enchessant_core::classify::MoveClass;
use enchessant_core::moves;
use enchessant_core::shakmaty::{Chess, Color, File, Move, Piece, Position, Rank, Square};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::{assets, theme};

/// Room left of and below the board for the coordinates.
pub const GUTTER: Pixels = px(24.);

/// A legal move was dropped on the board. The board does not apply it itself.
pub struct MoveMade(pub Move);

pub struct BoardState {
    position: Chess,
    last_move: Option<(Square, Square)>,
    /// What the last move was judged to be.
    pub class: Option<MoveClass>,
    /// The side shown at the bottom.
    orientation: Color,
    /// Edge length of the eight by eight squares.
    pub size: Pixels,
    dragging: Option<Square>,
    arrow_start: Option<Square>,
    arrow: Option<(Square, Square)>,
}

/// The board was turned around.
pub struct Flipped;

impl EventEmitter<MoveMade> for BoardState {}
impl EventEmitter<Flipped> for BoardState {}

impl Default for BoardState {
    fn default() -> Self {
        Self {
            position: Chess::default(),
            last_move: None,
            class: None,
            orientation: Color::White,
            size: px(480.),
            dragging: None,
            arrow_start: None,
            arrow: None,
        }
    }
}

impl BoardState {
    pub fn show(
        &mut self,
        position: Chess,
        last_move: Option<(Square, Square)>,
        cx: &mut Context<Self>,
    ) {
        self.position = position;
        self.last_move = last_move;
        self.class = None;
        self.arrow = None;
        cx.notify();
    }

    pub fn orientation(&self) -> Color {
        self.orientation
    }

    pub fn flip(&mut self, cx: &mut Context<Self>) {
        self.orientation = !self.orientation;
        cx.emit(Flipped);
        cx.notify();
    }

    fn try_move(&mut self, from: Square, to: Square, cx: &mut Context<Self>) {
        self.dragging = None;
        if let Some(mv) = moves::find_move(&self.position, from, to) {
            cx.emit(MoveMade(mv));
        }
        cx.notify();
    }

    fn square_at(&self, row: u32, column: u32) -> Square {
        let (file, rank) = match self.orientation {
            Color::White => (column, 7 - row),
            Color::Black => (7 - column, row),
        };
        Square::from_coords(File::new(file), Rank::new(rank))
    }

    fn render_square(
        &self,
        square: Square,
        dragging: Option<Square>,
        targets: &[Square],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let size = self.size / 8.;
        let piece = self.position.board().piece_at(square);
        let moved = self
            .last_move
            .is_some_and(|(from, to)| square == from || square == to);
        let background = if square.is_light() {
            theme::light_square()
        } else {
            theme::dark_square()
        };
        let draggable = piece.filter(|piece| piece.color == self.position.turn());
        let board = cx.weak_entity();

        div()
            .id(("square", usize::from(square)))
            .debug_selector(|| square.to_string())
            .relative()
            .flex_none()
            .size(size)
            .bg(background)
            .when(moved || dragging == Some(square), |this| {
                let color = self
                    .class
                    .filter(|_| moved)
                    .map_or_else(theme::highlight, theme::class_highlight);
                this.child(div().absolute().size_full().bg(color))
            })
            .when_some(piece.filter(|_| dragging != Some(square)), |this, piece| {
                this.child(img(piece_asset(piece)).absolute().size(size))
            })
            .when(targets.contains(&square), |this| {
                this.child(target_hint(size, piece.is_some()))
            })
            .when_some(draggable, |this, piece| {
                this.cursor_grab().on_drag(
                    DraggedPiece {
                        from: square,
                        piece,
                        size,
                    },
                    move |dragged, _, _, cx| {
                        board
                            .update(cx, |board, cx| {
                                board.dragging = Some(dragged.from);
                                cx.notify();
                            })
                            .ok();
                        cx.new(|_| *dragged)
                    },
                )
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedPiece, _, cx| {
                this.try_move(dragged.from, square, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.arrow = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, _| this.arrow_start = Some(square)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    // A right click without dragging removes the arrow.
                    if let Some(start) = this.arrow_start.take() {
                        this.arrow = (start != square).then_some((start, square));
                        cx.notify();
                    }
                }),
            )
    }

    /// The centre of a square, relative to the top left corner of the board.
    fn centre(&self, square: Square) -> Point<Pixels> {
        let (file, rank) = (square.file().to_u32(), square.rank().to_u32());
        let (column, row) = match self.orientation {
            Color::White => (file, 7 - rank),
            Color::Black => (7 - file, rank),
        };
        let size = self.size / 8.;
        point(size * (column as f32 + 0.5), size * (row as f32 + 0.5))
    }
}

impl Render for BoardState {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A piece released outside the board ends the drag without a drop.
        let dragging = self.dragging.filter(|_| cx.has_active_drag());
        let targets = dragging
            .map(|from| moves::destinations(&self.position, from))
            .unwrap_or_default();
        let square_size = self.size / 8.;
        let coordinate = |label: char| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string())
        };

        let ranks = div()
            .flex()
            .flex_col()
            .w(GUTTER)
            .children((0..8).map(|row| {
                coordinate(self.square_at(row, 0).rank().char())
                    .w(GUTTER)
                    .h(square_size)
            }));
        let files = div().flex().pl(GUTTER).children((0..8).map(|column| {
            coordinate(self.square_at(7, column).file().char())
                .w(square_size)
                .h(GUTTER)
        }));
        let arrow = self
            .arrow
            .map(|(from, to)| (self.centre(from), self.centre(to)));

        // The icon sits on the corner of the square the move went to, over
        // the neighbouring squares.
        let badge = self.class.zip(self.last_move).map(|(class, (_, to))| {
            let size = square_size * 0.4;
            let corner = self.centre(to) + point(square_size * 0.5, square_size * -0.5);
            img(assets::move_icon(class))
                .absolute()
                .left(corner.x - size * 0.5)
                .top(corner.y - size * 0.5)
                .size(size)
        });

        let squares = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .size(self.size)
            .children((0..8).map(|row| {
                div().flex().children((0..8).map(|column| {
                    let square = self.square_at(row, column);
                    self.render_square(square, dragging, &targets, cx)
                }))
            }))
            .children(badge)
            .when_some(arrow, |this, (from, to)| {
                this.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            paint_arrow(
                                bounds.origin + from,
                                bounds.origin + to,
                                square_size,
                                window,
                            );
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            });

        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(div().flex().child(ranks).child(squares))
            .child(files)
    }
}

/// The piece under the pointer. GPUI keeps it where it was grabbed.
#[derive(Clone, Copy)]
struct DraggedPiece {
    from: Square,
    piece: Piece,
    size: Pixels,
}

impl Render for DraggedPiece {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        img(piece_asset(self.piece)).size(self.size)
    }
}

/// A dot on an empty square, a ring around a piece that can be captured.
fn target_hint(size: Pixels, capture: bool) -> Div {
    let hint = div().absolute().rounded_full();
    if capture {
        hint.size_full()
            .border(size * 0.08)
            .border_color(theme::target())
    } else {
        hint.size(size * 0.3)
            .top(size * 0.35)
            .left(size * 0.35)
            .bg(theme::target())
    }
}

fn paint_arrow(from: Point<Pixels>, to: Point<Pixels>, square: Pixels, window: &mut Window) {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    let length = dx.hypot(dy);
    let (ux, uy) = (dx / length, dy / length);
    let square = f32::from(square);
    let (shaft, head, head_length) = (square * 0.09, square * 0.24, square * 0.4);
    // A point `along` the arrow and `across` it, measured from its start.
    let at = |along: f32, across: f32| {
        from + point(px(ux * along - uy * across), px(uy * along + ux * across))
    };
    let neck = length - head_length;

    let mut path = PathBuilder::fill();
    path.move_to(at(square * 0.3, shaft));
    path.line_to(at(neck, shaft));
    path.line_to(at(neck, head));
    path.line_to(at(length, 0.));
    path.line_to(at(neck, -head));
    path.line_to(at(neck, -shaft));
    path.line_to(at(square * 0.3, -shaft));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, theme::arrow());
    }
}

fn piece_asset(piece: Piece) -> SharedString {
    let color = piece.color.char();
    let role = piece.role.char();
    format!("pieces/{color}{role}.svg").into()
}

#[cfg(test)]
mod tests {
    // No glob imports from GPUI: its `test` macro would shadow the built-in one.
    use super::{BoardState, MoveMade};
    use enchessant_core::{
        game::Ply,
        shakmaty::{Chess, Position, Square, Square::*},
    };
    use gpui_kit::{
        Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    };

    /// A board that applies the moves made on it, as the main window does.
    fn open_board(cx: &mut TestAppContext) -> (Entity<BoardState>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let (board, cx) = cx.add_window_view(|_, _| BoardState::default());
        cx.update(|_, cx| {
            cx.subscribe(&board, |board, MoveMade(mv), cx| {
                board.update(cx, |board, cx| {
                    let ply = Ply::new(&board.position, *mv);
                    board.show(ply.position.clone(), ply.squares(), cx);
                });
            })
            .detach();
        });
        (board, cx)
    }

    fn centre_of(square: Square, cx: &mut VisualTestContext) -> Point<Pixels> {
        // Debug selectors must be 'static.
        let name: &'static str = square.to_string().leak();
        cx.debug_bounds(name).expect("square is drawn").center()
    }

    fn drag(
        button: MouseButton,
        from: Point<Pixels>,
        to: Point<Pixels>,
        cx: &mut VisualTestContext,
    ) {
        let none = Modifiers::default();
        cx.simulate_mouse_down(from, button, none);
        cx.simulate_mouse_move(from + point(px(10.), px(10.)), button, none);
        cx.simulate_mouse_move(to, button, none);
        cx.simulate_mouse_up(to, button, none);
    }

    fn drag_squares(button: MouseButton, from: Square, to: Square, cx: &mut VisualTestContext) {
        let (from, to) = (centre_of(from, cx), centre_of(to, cx));
        drag(button, from, to, cx);
    }

    #[gpui::test]
    fn dragging_makes_a_legal_move(cx: &mut TestAppContext) {
        let (board, cx) = open_board(cx);
        drag_squares(MouseButton::Left, E2, E4, cx);
        board.read_with(cx, |board, _| {
            assert!(board.position.board().piece_at(E4).is_some());
            assert_eq!(board.last_move, Some((E2, E4)));
        });
    }

    #[gpui::test]
    fn illegal_and_off_board_drops_change_nothing(cx: &mut TestAppContext) {
        let (board, cx) = open_board(cx);
        drag_squares(MouseButton::Left, E2, E5, cx);
        let from = centre_of(E2, cx);
        drag(MouseButton::Left, from, point(px(2000.), px(2000.)), cx);
        board.read_with(cx, |board, _| {
            assert_eq!(board.position, Chess::default());
            assert_eq!(board.last_move, None);
        });
    }

    #[gpui::test]
    fn moves_work_on_a_flipped_board(cx: &mut TestAppContext) {
        let (board, cx) = open_board(cx);
        board.update(cx, |board, cx| board.flip(cx));
        cx.run_until_parked();
        drag_squares(MouseButton::Left, G1, F3, cx);
        board.read_with(cx, |board, _| {
            assert!(board.position.board().piece_at(F3).is_some());
        });
    }

    #[gpui::test]
    fn right_drag_draws_an_arrow_and_right_click_removes_it(cx: &mut TestAppContext) {
        let (board, cx) = open_board(cx);
        drag_squares(MouseButton::Right, G1, F3, cx);
        board.read_with(cx, |board, _| assert_eq!(board.arrow, Some((G1, F3))));

        let at = centre_of(A4, cx);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        board.read_with(cx, |board, _| assert_eq!(board.arrow, None));
    }
}
