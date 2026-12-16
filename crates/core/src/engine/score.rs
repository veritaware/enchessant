//! Engine evaluations.

use shakmaty::Color;

/// An evaluation from White's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Score {
    /// Hundredths of a pawn.
    Centipawns(i32),
    /// Mate in this many moves, delivered by `winner`.
    Mate { winner: Color, moves: u32 },
}

impl Score {
    /// White's expected share of the point, from 0 to 1.
    pub fn white_share(self) -> f32 {
        match self {
            // The curve Lichess fitted to the outcomes of real games.
            Self::Centipawns(cp) => 1.0 / (1.0 + (-0.003_682_08 * cp as f32).exp()),
            Self::Mate { winner, .. } => winner.fold_wb(1.0, 0.0),
        }
    }
}

impl std::fmt::Display for Score {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Centipawns(0) => f.write_str("0.00"),
            Self::Centipawns(cp) => write!(f, "{:+.2}", f64::from(cp) / 100.0),
            Self::Mate { winner, moves } => {
                let sign = winner.fold_wb("", "-");
                write!(f, "{sign}M{moves}")
            }
        }
    }
}
