//! The parts of the Universal Chess Interface the application reads.

use shakmaty::Color;

use super::Score;

/// One of the engine's candidate continuations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 1 is the best line.
    pub rank: u32,
    pub depth: u32,
    pub score: Score,
    /// Moves in UCI notation.
    pub moves: Vec<String>,
}

/// Reads an `info` line that carries an exact score and a variation. `turn` is
/// the side to move, whose point of view UCI scores are given from.
pub fn parse_info(line: &str, turn: Color) -> Option<Line> {
    let mut words = line.split_whitespace();
    if words.next()? != "info" {
        return None;
    }
    let (mut rank, mut depth, mut score) = (1, None, None);
    while let Some(word) = words.next() {
        match word {
            "depth" => depth = words.next()?.parse().ok(),
            "multipv" => rank = words.next()?.parse().ok()?,
            "score" => {
                let kind = words.next()?;
                let value: i32 = words.next()?.parse().ok()?;
                score = match kind {
                    "cp" => Some(Score::Centipawns(turn.fold_wb(value, -value))),
                    "mate" => Some(Score::Mate {
                        winner: if value > 0 { turn } else { !turn },
                        moves: value.unsigned_abs(),
                    }),
                    _ => None,
                };
            }
            // A bound is not an evaluation yet.
            "lowerbound" | "upperbound" => return None,
            // Free text runs to the end of the line.
            "string" => return None,
            // The variation is always last.
            "pv" => {
                return Some(Line {
                    rank,
                    depth: depth?,
                    score: score?,
                    moves: words.map(str::to_owned).collect(),
                });
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_line() {
        let info = "info depth 12 seldepth 14 multipv 2 score cp 30 nodes 9 pv e2e4 e7e5";
        let line = parse_info(info, Color::White).unwrap();
        assert_eq!((line.rank, line.depth), (2, 12));
        assert_eq!(line.score, Score::Centipawns(30));
        assert_eq!(line.moves, ["e2e4", "e7e5"]);
    }

    #[test]
    fn scores_are_turned_to_whites_point_of_view() {
        let cp = parse_info("info depth 1 score cp 50 pv e7e5", Color::Black).unwrap();
        assert_eq!(cp.score.to_string(), "-0.50");
        let mate = parse_info("info depth 1 score mate -3 pv e7e5", Color::Black).unwrap();
        assert_eq!(mate.score.to_string(), "M3");
    }

    #[test]
    fn skips_bounds_and_other_output() {
        for info in [
            "info depth 9 score cp 12 lowerbound pv e2e4",
            "info depth 9 currmove e2e4 currmovenumber 1",
            "info string NNUE evaluation using nn.nnue",
            "bestmove e2e4",
        ] {
            assert_eq!(parse_info(info, Color::White), None, "{info}");
        }
    }
}
