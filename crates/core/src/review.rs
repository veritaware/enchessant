//! Evaluating every position of a game, last position first. The engine work
//! happens elsewhere; this keeps track of what is done and what is next.

use shakmaty::{Chess, Position};

use crate::{
    engine::{Line, Score},
    game::Game,
};

/// What the engine made of one position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eval {
    /// The best line.
    pub line: Line,
    /// The score of the second best move. `None` if there is no other move.
    pub second: Option<Score>,
}

pub struct Review {
    /// By position: 0 is the start, `n` is after the `n`th half-move.
    evals: Vec<Option<Eval>>,
    /// Positions still to do, the next one last.
    pending: Vec<usize>,
}

impl Review {
    /// Plans the review of `game`. Positions that need no engine, because the
    /// game is over there or `cached` knows them, are filled in at once. A
    /// cached evaluation lacking the second best move is not enough.
    pub fn new(game: &Game, mut cached: impl FnMut(&Chess) -> Option<Eval>) -> Self {
        let count = game.plies.len() + 1;
        let mut evals = vec![None; count];
        let mut pending = Vec::new();
        for (index, slot) in evals.iter_mut().enumerate() {
            let position = game.position_after(index);
            *slot = finished_game(position).or_else(|| {
                cached(position)
                    .filter(|eval| eval.second.is_some() || position.legal_moves().len() == 1)
            });
            if slot.is_none() {
                pending.push(index);
            }
        }
        // Popping from the end then starts with the last position.
        Self { evals, pending }
    }

    /// The position to evaluate next.
    pub fn take_next(&mut self) -> Option<usize> {
        self.pending.pop()
    }

    pub fn record(&mut self, index: usize, eval: Eval) {
        self.evals[index] = Some(eval);
    }

    /// Puts a position back, as when its search was cut short.
    pub fn retry(&mut self, index: usize) {
        self.pending.push(index);
    }

    /// How many positions have an evaluation, out of how many there are.
    pub fn progress(&self) -> (usize, usize) {
        (self.evals.len() - self.pending.len(), self.evals.len())
    }

    /// By position, as in `Game::position_after`.
    pub fn evals(&self) -> &[Option<Eval>] {
        &self.evals
    }
}

/// The evaluation of a position where the game has ended.
fn finished_game(position: &Chess) -> Option<Eval> {
    let score = if position.is_checkmate() {
        Score::Mate {
            winner: !position.turn(),
            moves: 0,
        }
    } else if position.is_game_over() {
        Score::Centipawns(0)
    } else {
        return None;
    };
    Some(Eval {
        line: Line {
            rank: 1,
            depth: 0,
            score,
            moves: Vec::new(),
        },
        second: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pgn::parse_pgn;

    fn game(pgn: &str) -> Game {
        parse_pgn(pgn.as_bytes()).remove(0).unwrap()
    }

    fn eval(cp: i32) -> Eval {
        Eval {
            line: Line {
                rank: 1,
                depth: 10,
                score: Score::Centipawns(cp),
                moves: vec![],
            },
            second: Some(Score::Centipawns(cp - 10)),
        }
    }

    #[test]
    fn works_backwards_from_the_last_position() {
        let game = game("1. e4 e5 2. Nf3 *");
        let mut review = Review::new(&game, |_| None);
        assert_eq!(review.progress(), (0, 4));
        assert_eq!(review.take_next(), Some(3));
        review.record(3, eval(30));
        assert_eq!(review.take_next(), Some(2));
        review.retry(2);
        assert_eq!(review.take_next(), Some(2));
        assert_eq!(review.take_next(), Some(1));
        assert_eq!(review.take_next(), Some(0));
        assert_eq!(review.take_next(), None);
    }

    #[test]
    fn skips_what_is_known() {
        let game = game("1. f3 e5 2. g4 Qh4# 0-1");
        let known = game.position_after(2).clone();
        let review = Review::new(&game, |position| (*position == known).then(|| eval(-40)));
        // The mate needs no engine; neither does the cached position.
        assert_eq!(review.progress(), (2, 5));
        let mate = review.evals()[4].as_ref().unwrap();
        assert_eq!(mate.line.score.to_string(), "-M0");
        assert_eq!(review.evals()[2], Some(eval(-40)));
    }

    #[test]
    fn an_evaluation_without_a_second_move_is_redone() {
        let game = game("1. e4 *");
        let review = Review::new(&game, |_| {
            Some(Eval {
                second: None,
                ..eval(20)
            })
        });
        assert_eq!(review.progress(), (0, 2));
    }
}
