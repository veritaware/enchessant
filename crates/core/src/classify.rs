//! Judging the moves of an analysed game, much as chess.com does. Its method is
//! not public, so this is an approximation.

use shakmaty::{Chess, Color, Move, Position, Role, Square, uci::UciMove};

use crate::{book, engine::Score, game::Game, review::Eval};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveClass {
    /// A sound sacrifice.
    Brilliant,
    /// The only good move.
    Great,
    /// The engine's choice.
    Best,
    Excellent,
    Good,
    /// Opening theory that does not throw the position away.
    Book,
    Inaccuracy,
    Mistake,
    /// A chance thrown away: a mate, a capture, or the opponent's error left
    /// unpunished.
    Miss,
    Blunder,
    /// The only legal move.
    Forced,
}

// Losses of winning chances, from 0 to 1, at which a move is no longer
// excellent, good, an inaccuracy and a mistake.
const GOOD: f32 = 0.02;
const INACCURACY: f32 = 0.05;
const MISTAKE: f32 = 0.10;
const BLUNDER: f32 = 0.20;
/// How much worse the second best move must be for the best to be great.
const ONLY_MOVE: f32 = 0.10;
/// Winning chances at which a sacrifice is no longer needed to win.
const ALREADY_WON: f32 = 0.95;
/// Material, in pawns, that a move must give up to count as a sacrifice.
const SACRIFICE: i32 = 2;

/// The class of each half-move of `game`, where `evals` holds what is known of
/// its positions, as in `Game::position_after`. A move is left unclassified
/// until the positions on both sides of it are evaluated.
pub fn classify_game(game: &Game, evals: &[Option<Eval>]) -> Vec<Option<MoveClass>> {
    (0..game.plies.len())
        .map(|index| classify(game, evals, index))
        .collect()
}

fn classify(game: &Game, evals: &[Option<Eval>], index: usize) -> Option<MoveClass> {
    let eval = |count: usize| evals.get(count)?.as_ref();
    let (before, after) = (eval(index)?, eval(index + 1)?);
    let position = game.position_after(index);
    let ply = &game.plies[index];

    let mover = position.turn();
    let chances = |score: Score| mover.fold_wb(score.white_share(), 1.0 - score.white_share());
    let had = chances(before.line.score);
    let has = chances(after.line.score);
    let loss = (had - has).max(0.0);

    // Named lines include traps, whose losing moves are no theory to follow.
    if loss < MISTAKE && book::contains(&ply.position) {
        return Some(MoveClass::Book);
    }
    if position.legal_moves().len() == 1 {
        return Some(MoveClass::Forced);
    }

    let best = ply.position.is_checkmate()
        || before.line.moves.first().is_some_and(|text| {
            *text == ply.mv.to_uci(shakmaty::CastlingMode::Standard).to_string()
        });

    // The engine's choice can seem to lose a little, as the position after it
    // is searched further than it was from before.
    if best || loss < GOOD {
        let second = before.second.map(chances);
        if has >= 0.5
            && second.is_none_or(|second| second < ALREADY_WON)
            && is_sacrifice(position, ply.mv, &ply.position)
        {
            return Some(MoveClass::Brilliant);
        }
        let previous = index.checked_sub(1).map(|i| game.plies[i].mv);
        // Mate speaks for itself.
        if best
            && !ply.position.is_checkmate()
            && second.is_some_and(|second| had - second >= ONLY_MOVE)
            && !is_obvious_capture(position, ply.mv, previous)
        {
            return Some(MoveClass::Great);
        }
        if best {
            return Some(MoveClass::Best);
        }
    }

    let missed_mate = mates(before.line.score, mover) && !mates(after.line.score, mover);
    // The chances before the opponent's last move.
    let earlier = index
        .checked_sub(1)
        .and_then(eval)
        .map(|earlier| chances(earlier.line.score));
    let no_worse = earlier.is_none_or(|earlier| has >= earlier - INACCURACY);
    // That move gave something away, and this one only hands it back.
    let missed_chance =
        loss >= MISTAKE && no_worse && earlier.is_some_and(|earlier| had - earlier >= MISTAKE);
    if (missed_mate && has >= 0.5) || missed_chance {
        return Some(MoveClass::Miss);
    }
    // Passing up a capture that mattered is worse than a slip.
    if loss >= INACCURACY && best_move(position, before).is_some_and(|mv| mv.is_capture()) {
        return Some(if no_worse {
            MoveClass::Miss
        } else {
            MoveClass::Blunder
        });
    }

    Some(match loss {
        loss if loss < GOOD => MoveClass::Excellent,
        loss if loss < INACCURACY => MoveClass::Good,
        loss if loss < MISTAKE => MoveClass::Inaccuracy,
        loss if loss < BLUNDER => MoveClass::Mistake,
        _ => MoveClass::Blunder,
    })
}

/// The engine's choice in `position`.
fn best_move(position: &Chess, eval: &Eval) -> Option<Move> {
    let uci: UciMove = eval.line.moves.first()?.parse().ok()?;
    uci.to_move(position).ok()
}

fn mates(score: Score, color: Color) -> bool {
    matches!(score, Score::Mate { winner, .. } if winner == color)
}

fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 0,
    }
}

/// The material the side to move can win by trading on `square`.
fn exchange_gain(position: &Chess, square: Square) -> i32 {
    let capture = position
        .legal_moves()
        .into_iter()
        .filter(|mv| mv.to() == square && mv.is_capture())
        // The cheapest piece takes first.
        .min_by_key(|mv| match mv.role() {
            Role::King => i32::MAX,
            role => value(role),
        });
    let Some(mv) = capture else {
        return 0;
    };
    let taken = mv.capture().map_or(0, value);
    let mut next = position.clone();
    next.play_unchecked(mv);
    // Nobody is made to trade at a loss.
    (taken - exchange_gain(&next, square)).max(0)
}

/// Whether `mv` leaves the opponent able to win a piece that was not to be had
/// before, for more than the move itself took.
fn is_sacrifice(before: &Chess, mv: Move, after: &Chess) -> bool {
    // What the opponent could already win, had it been their turn. Not known
    // when the mover is in check.
    let threatened = before.clone().swap_turn().ok();
    let taken = mv.capture().map_or(0, value);
    after
        .board()
        .by_color(before.turn())
        .into_iter()
        .filter(|&square| {
            !matches!(
                after.board().role_at(square),
                Some(Role::Pawn | Role::King) | None
            )
        })
        .any(|square| {
            let origin = if square == mv.to() {
                mv.from().unwrap_or(square)
            } else {
                square
            };
            exchange_gain(after, square) - taken >= SACRIFICE
                && threatened
                    .as_ref()
                    .is_none_or(|position| exchange_gain(position, origin) == 0)
        })
}

/// A recapture, or taking material that is simply there to be taken. Finding
/// these is no feat, even when nothing else will do.
fn is_obvious_capture(position: &Chess, mv: Move, previous: Option<Move>) -> bool {
    mv.is_capture()
        && (previous.is_some_and(|last| last.is_capture() && last.to() == mv.to())
            || exchange_gain(position, mv.to()) > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Line, game::Ply, parse_fen};
    use shakmaty::CastlingMode;

    const QUIET: &str = "4k3/pppp4/8/8/8/8/PPPP4/4K2R w - - 0 1";

    fn game(fen: &str, moves: &str) -> Game {
        let mut game = Game::from_position(parse_fen(fen).unwrap());
        for text in moves.split_whitespace() {
            let position = game.position_after(game.plies.len()).clone();
            let mv = text.parse::<UciMove>().unwrap().to_move(&position).unwrap();
            game.plies.push(Ply::new(&position, mv));
        }
        game
    }

    /// An evaluation with the given best move and scores, in centipawns.
    fn eval(score: i32, best: &str, second: i32) -> Option<Eval> {
        Some(Eval {
            line: Line {
                rank: 1,
                depth: 20,
                score: Score::Centipawns(score),
                moves: vec![best.into()],
            },
            second: Some(Score::Centipawns(second)),
        })
    }

    fn mate(winner: Color, best: &str) -> Option<Eval> {
        let mut eval = eval(0, best, 0)?;
        eval.line.score = Score::Mate { winner, moves: 2 };
        Some(eval)
    }

    /// The class of the only move made from `fen`.
    fn single(fen: &str, mv: &str, before: Option<Eval>, after: Option<Eval>) -> MoveClass {
        classify_game(&game(fen, mv), &[before, after])[0].expect("both sides are known")
    }

    #[test]
    fn grades_by_the_chances_lost() {
        let class = |after| single(QUIET, "a2a3", eval(0, "h1h8", 0), eval(after, "", 0));
        assert_eq!(class(0), MoveClass::Excellent);
        assert_eq!(class(-30), MoveClass::Good);
        assert_eq!(class(-80), MoveClass::Inaccuracy);
        assert_eq!(class(-150), MoveClass::Mistake);
        assert_eq!(class(-400), MoveClass::Blunder);
    }

    #[test]
    fn chances_are_those_of_the_mover() {
        let fen = "4k2r/pppp4/8/8/8/8/PPPP4/4K3 b - - 0 1";
        let class = single(fen, "a7a6", eval(0, "h8h1", 0), eval(400, "", 0));
        assert_eq!(class, MoveClass::Blunder);
    }

    #[test]
    fn the_engines_choice_is_best() {
        let class = single(QUIET, "a2a3", eval(50, "a2a3", 45), eval(20, "", 0));
        assert_eq!(class, MoveClass::Best);
    }

    #[test]
    fn the_only_good_move_is_great() {
        let class = single(QUIET, "a2a3", eval(0, "a2a3", -300), eval(0, "", 0));
        assert_eq!(class, MoveClass::Great);
    }

    #[test]
    fn mating_is_best_rather_than_great() {
        let fen = "6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1";
        let class = single(fen, "a1a8", eval(900, "a1a8", 0), mate(Color::White, ""));
        assert_eq!(class, MoveClass::Best);
    }

    #[test]
    fn taking_a_free_piece_is_not_great() {
        let fen = "4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1";
        let class = single(fen, "e4d5", eval(100, "e4d5", -800), eval(100, "", 0));
        assert_eq!(class, MoveClass::Best);
    }

    #[test]
    fn a_sound_sacrifice_is_brilliant() {
        // The bishop takes a pawn the king defends.
        let fen = "6k1/5ppp/8/8/8/3B4/5PPP/6K1 w - - 0 1";
        let class = |after| single(fen, "d3h7", eval(150, "d3h7", 140), eval(after, "", 0));
        assert_eq!(class(150), MoveClass::Brilliant);
        // Giving up a bishop for a worse position is nothing to praise.
        assert_eq!(class(-150), MoveClass::Best);
    }

    #[test]
    fn leaving_a_piece_to_be_taken_is_a_sacrifice_only_when_new() {
        // The pawn goes on shielding the knight from the rook.
        let fen = "3r2k1/8/8/8/8/8/3P4/3N2K1 w - - 0 1";
        let uncovered = game(fen, "d2d4");
        let ply = &uncovered.plies[0];
        assert!(!is_sacrifice(&uncovered.start, ply.mv, &ply.position));

        // Capturing to the side uncovers the knight: a pawn for a knight.
        let fen = "3r2k1/8/8/4p3/3P4/8/8/3N2K1 w - - 0 1";
        let uncovered = game(fen, "d4e5");
        let ply = &uncovered.plies[0];
        assert!(is_sacrifice(&uncovered.start, ply.mv, &ply.position));

        // The knight was already attacked before the king moved.
        let fen = "3r2k1/8/8/8/8/8/8/3N2K1 w - - 0 1";
        let ignored = game(fen, "g1f2");
        let ply = &ignored.plies[0];
        assert!(!is_sacrifice(&ignored.start, ply.mv, &ply.position));
    }

    #[test]
    fn an_even_trade_is_no_sacrifice() {
        let fen = "4k3/8/2p5/3n4/8/2N5/8/4K3 w - - 0 1";
        let trade = game(fen, "c3d5");
        let ply = &trade.plies[0];
        assert!(!is_sacrifice(&trade.start, ply.mv, &ply.position));
    }

    #[test]
    fn letting_a_mate_slip_is_a_miss() {
        let class = single(QUIET, "a2a3", mate(Color::White, "h1h8"), eval(900, "", 0));
        assert_eq!(class, MoveClass::Miss);
    }

    #[test]
    fn leaving_an_error_unpunished_is_a_miss() {
        let game = game(QUIET, "a2a3 a7a6");
        let classes = |last| {
            let evals = [eval(0, "h1h8", 0), eval(-300, "d7d5", 0), eval(last, "", 0)];
            // White's move blundered; Black's reply is what is judged.
            classify_game(&game, &evals)[1]
        };
        assert_eq!(classes(0), Some(MoveClass::Miss));
        // Ending up worse than before the chance is an error of its own.
        assert_eq!(classes(300), Some(MoveClass::Blunder));
    }

    #[test]
    fn a_missed_capture_is_a_miss_or_a_blunder() {
        // From a rated game: 20...Qc7 instead of taking the knight on c6.
        let game = crate::pgn::parse_pgn(
            b"1. d4 d5 2. Nc3 Nc6 3. Bf4 f5 4. Nb5 Nf6 5. Nxc7+ Kf7 6. Nxa8 Be6 7. Nf3 Qxa8 \
              8. e3 g6 9. Bb5 Bg7 10. O-O a6 11. Ba4 b5 12. Bb3 Ne4 13. Qd3 Nb4 14. Qe2 Qa7 \
              15. a3 Nc6 16. Rad1 h5 17. a4 bxa4 18. Bxa4 Nb4 19. Ne5+ Kf6 20. Nc6 Qc7 *",
        )
        .remove(0)
        .unwrap();
        let class = |earlier, after| {
            let mut evals = vec![None; game.plies.len() + 1];
            evals[38] = eval(earlier, "", 0);
            evals[39] = eval(510, "b4c6", 667);
            evals[40] = eval(after, "", 0);
            classify_game(&game, &evals)[39]
        };
        assert_eq!(class(820, 1057), Some(MoveClass::Miss));
        // The engine's scores vary enough to put the loss under a mistake's.
        assert_eq!(class(820, 850), Some(MoveClass::Miss));
        // Had Black been doing better before White's move, this throws that away.
        assert_eq!(class(400, 1057), Some(MoveClass::Blunder));
    }

    #[test]
    fn theory_and_only_moves_need_no_judging() {
        let start = crate::to_fen(&Chess::default());
        let class = |after| single(&start, "e2e4", eval(30, "d2d4", 25), eval(after, "", 0));
        assert_eq!(class(0), MoveClass::Book);
        // A known line is no excuse for a losing move.
        assert_eq!(class(-500), MoveClass::Blunder);

        let fen = "k7/8/8/8/8/8/1r6/K7 w - - 0 1";
        let class = single(fen, "a1b2", eval(0, "a1b2", 0), eval(0, "", 0));
        assert_eq!(class, MoveClass::Forced);
    }

    #[test]
    fn waits_for_both_positions() {
        let game = game(QUIET, "a2a3 a7a6");
        let evals = [None, eval(0, "a7a6", 0), eval(0, "", 0)];
        assert_eq!(classify_game(&game, &evals), [None, Some(MoveClass::Best)]);
    }

    #[test]
    fn castling_matches_the_engines_move() {
        let fen = "4k3/pppp4/8/8/8/8/PPPP4/4K2R w K - 0 1";
        assert_eq!(
            game(fen, "e1g1").plies[0]
                .mv
                .to_uci(CastlingMode::Standard)
                .to_string(),
            "e1g1"
        );
        let class = single(fen, "e1g1", eval(50, "e1g1", 40), eval(50, "", 0));
        assert_eq!(class, MoveClass::Best);
    }
}
