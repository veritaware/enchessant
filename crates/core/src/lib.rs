//! UI-independent chess logic.

pub mod book;
pub mod classify;
pub mod engine;
pub mod game;
pub mod moves;
pub mod pgn;
pub mod review;
pub mod store;

pub use shakmaty;

use shakmaty::{CastlingMode, Chess, EnPassantMode, PositionError, fen::Fen};

pub fn to_fen(position: &Chess) -> String {
    Fen::from_position(position, EnPassantMode::Legal).to_string()
}

/// Parses a FEN string into a legal position.
///
/// Trailing fields may be omitted, so a bare piece placement is accepted.
pub fn parse_fen(input: &str) -> Result<Chess, FenError> {
    let fen: Fen = input.trim().parse().map_err(FenError::Syntax)?;
    fen.into_position(CastlingMode::Standard)
        // Positions with promoted or extra pieces are still worth analysing.
        .or_else(PositionError::ignore_too_much_material)
        .map_err(|error| FenError::Illegal(Box::new(error)))
}

#[derive(Debug)]
pub enum FenError {
    Syntax(shakmaty::fen::ParseFenError),
    Illegal(Box<PositionError<Chess>>),
}

impl std::fmt::Display for FenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::Illegal(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for FenError {}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{Color, Position, Role, Square};

    #[test]
    fn places_pieces_and_side_to_move() {
        let position = parse_fen("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1").unwrap();
        let pawn = position.board().piece_at(Square::E2).unwrap();
        assert_eq!((pawn.color, pawn.role), (Color::White, Role::Pawn));
        assert_eq!(position.turn(), Color::Black);
    }

    #[test]
    fn accepts_bare_placement() {
        assert!(parse_fen("  4k3/8/8/8/8/8/8/4K3 ").is_ok());
    }

    #[test]
    fn accepts_extra_material() {
        assert!(parse_fen("4k3/8/8/8/8/8/PPPPPPPP/QQQQKQQQ w - - 0 1").is_ok());
    }

    #[test]
    fn rejects_bad_syntax() {
        assert!(matches!(parse_fen("not a fen"), Err(FenError::Syntax(_))));
    }

    #[test]
    fn rejects_illegal_position() {
        assert!(matches!(
            parse_fen("8/8/8/8/8/8/8/8 w - - 0 1"),
            Err(FenError::Illegal(_))
        ));
    }
}
