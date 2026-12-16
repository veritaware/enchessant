//! Legal moves as a board UI sees them: from one square to another.

use shakmaty::{CastlingMode, Chess, Move, Position, Role, Square};

/// The squares on which a piece standing on `from` can be dropped.
pub fn destinations(position: &Chess, from: Square) -> Vec<Square> {
    let mut squares: Vec<Square> = position
        .legal_moves()
        .iter()
        .filter(|m| m.from() == Some(from))
        .flat_map(|m| drop_squares(*m))
        .collect();
    squares.sort();
    squares.dedup();
    squares
}

/// The legal move made by dragging from `from` to `to`, if there is one.
///
/// Promotions are always to a queen for now.
pub fn find_move(position: &Chess, from: Square, to: Square) -> Option<Move> {
    position.legal_moves().into_iter().find(|m| {
        m.from() == Some(from)
            && matches!(m.promotion(), None | Some(Role::Queen))
            && drop_squares(*m).contains(&to)
    })
}

/// Castling is accepted on the king's destination and on the rook's square.
/// For every other move both are the same square.
fn drop_squares(m: Move) -> [Square; 2] {
    [
        m.to(),
        m.to_uci(CastlingMode::Standard).to().unwrap_or(m.to()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_fen;
    use shakmaty::Square::*;

    #[test]
    fn pawn_destinations() {
        assert_eq!(destinations(&Chess::default(), E2), [E3, E4]);
    }

    #[test]
    fn rejects_illegal_moves() {
        assert!(find_move(&Chess::default(), E2, E5).is_none());
        assert!(find_move(&Chess::default(), E7, E5).is_none());
    }

    #[test]
    fn pinned_piece_cannot_move() {
        let position = parse_fen("4r1k1/8/8/8/8/8/4B3/4K3 w - - 0 1").unwrap();
        assert!(destinations(&position, E2).is_empty());
    }

    #[test]
    fn castles_by_either_square() {
        let position = parse_fen("4k3/8/8/8/8/8/8/4K2R w K - 0 1").unwrap();
        assert!(find_move(&position, E1, G1).is_some_and(|m| m.is_castle()));
        assert!(find_move(&position, E1, H1).is_some_and(|m| m.is_castle()));
    }

    #[test]
    fn promotes_to_queen() {
        let position = parse_fen("8/P3k3/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let promotion = find_move(&position, A7, A8).unwrap().promotion();
        assert_eq!(promotion, Some(Role::Queen));
    }
}
