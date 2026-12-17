//! A game and a place in it.

use shakmaty::{CastlingMode, Chess, Color, Move, Position, Square, san::SanPlus};

/// One half-move together with the position it leads to.
#[derive(Debug, Clone)]
pub struct Ply {
    pub mv: Move,
    pub san: SanPlus,
    pub position: Chess,
}

impl Ply {
    /// `mv` must be legal in `before`.
    pub fn new(before: &Chess, mv: Move) -> Self {
        let mut position = before.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut position, mv);
        Self { mv, san, position }
    }

    /// The squares to highlight: where the piece left and where it arrived.
    pub fn squares(&self) -> Option<(Square, Square)> {
        let uci = self.mv.to_uci(CastlingMode::Standard);
        Some((uci.from()?, uci.to()?))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers {
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<String>,
    pub black_elo: Option<String>,
    pub result: Option<String>,
    pub event: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Game {
    pub headers: Headers,
    pub start: Chess,
    /// The main line.
    pub plies: Vec<Ply>,
}

impl Game {
    pub fn from_position(start: Chess) -> Self {
        Self {
            start,
            ..Self::default()
        }
    }

    /// The position after the first `count` half-moves.
    pub fn position_after(&self, count: usize) -> &Chess {
        match count.checked_sub(1) {
            Some(last) => &self.plies[last].position,
            None => &self.start,
        }
    }

    /// The number printed before the half-move at `index`, and who made it.
    pub fn move_number(&self, index: usize) -> (u32, Color) {
        let offset = usize::from(self.start.turn() == Color::Black) + index;
        let number = self.start.fullmoves().get() + (offset / 2) as u32;
        let color = if offset.is_multiple_of(2) {
            Color::White
        } else {
            Color::Black
        };
        (number, color)
    }
}

/// A game being browsed. Moves that leave the main line form a side line, which
/// is dropped on returning to the main line.
#[derive(Debug, Clone, Default)]
pub struct Session {
    game: Game,
    cursor: usize,
    side_line: Vec<Ply>,
}

impl Session {
    pub fn new(game: Game) -> Self {
        Self {
            game,
            ..Self::default()
        }
    }

    pub fn game(&self) -> &Game {
        &self.game
    }

    /// How many main line half-moves lead to where we are, or to where the
    /// side line branched off.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn side_line(&self) -> &[Ply] {
        &self.side_line
    }

    pub fn position(&self) -> &Chess {
        match self.side_line.last() {
            Some(ply) => &ply.position,
            None => self.game.position_after(self.cursor),
        }
    }

    /// Every position from the start of the game to the current one.
    pub fn positions(&self) -> impl DoubleEndedIterator<Item = &Chess> {
        let plies = self.game.plies[..self.cursor].iter().chain(&self.side_line);
        std::iter::once(&self.game.start).chain(plies.map(|ply| &ply.position))
    }

    /// The half-move that led to the current position.
    pub fn last_ply(&self) -> Option<&Ply> {
        self.side_line.last().or_else(|| {
            self.cursor
                .checked_sub(1)
                .map(|index| &self.game.plies[index])
        })
    }

    /// The moves that led from the start of the game to the current position.
    pub fn moves(&self) -> Vec<Move> {
        self.game.plies[..self.cursor]
            .iter()
            .chain(&self.side_line)
            .map(|ply| ply.mv)
            .collect()
    }

    /// `mv` must be legal in the current position.
    pub fn play(&mut self, mv: Move) {
        let next = self.game.plies.get(self.cursor);
        if self.side_line.is_empty() && next.is_some_and(|ply| ply.mv == mv) {
            self.cursor += 1;
            return;
        }
        let ply = Ply::new(self.position(), mv);
        if self.side_line.is_empty() && self.cursor == self.game.plies.len() {
            self.game.plies.push(ply);
            self.cursor += 1;
        } else {
            self.side_line.push(ply);
        }
    }

    pub fn back(&mut self) {
        if self.side_line.pop().is_none() {
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    /// Follows the main line; does nothing while in a side line.
    pub fn forward(&mut self) {
        if self.side_line.is_empty() {
            self.cursor = (self.cursor + 1).min(self.game.plies.len());
        }
    }

    /// Jumps to the main line position after `count` half-moves.
    pub fn go_to(&mut self, count: usize) {
        self.side_line.clear();
        self.cursor = count.min(self.game.plies.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{moves::find_move, parse_fen};
    use shakmaty::Square::*;

    fn play(session: &mut Session, from: Square, to: Square) {
        let mv = find_move(session.position(), from, to).expect("legal move");
        session.play(mv);
    }

    #[test]
    fn leaving_the_main_line_keeps_it() {
        let mut session = Session::default();
        play(&mut session, E2, E4);
        play(&mut session, E7, E5);
        session.back();
        play(&mut session, C7, C5);
        assert_eq!(session.game().plies.len(), 2);
        assert_eq!(session.side_line()[0].san.to_string(), "c5");

        session.forward();
        assert_eq!(session.side_line().len(), 1);
        session.back();
        session.forward();
        assert_eq!(session.last_ply().unwrap().san.to_string(), "e5");
    }

    #[test]
    fn replaying_the_main_line_move_advances() {
        let mut session = Session::default();
        play(&mut session, E2, E4);
        session.go_to(0);
        play(&mut session, E2, E4);
        assert_eq!(session.cursor(), 1);
        assert!(session.side_line().is_empty());
    }

    #[test]
    fn numbers_moves_when_black_starts() {
        let start = parse_fen("4k3/8/8/8/8/8/8/4K3 b - - 0 7").unwrap();
        let game = Game::from_position(start);
        assert_eq!(game.move_number(0), (7, Color::Black));
        assert_eq!(game.move_number(1), (8, Color::White));
    }
}
