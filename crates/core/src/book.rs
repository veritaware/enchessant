//! The opening book: which positions are known theory, and what they are
//! called. Positions are matched however they were reached, so transpositions
//! are recognised.

use std::{collections::HashMap, sync::LazyLock};

use shakmaty::{Chess, EnPassantMode, Position, san::San, zobrist::Zobrist64};

/// The lichess-org/chess-openings dataset, one file per ECO volume.
const DATA: [&str; 5] = [
    include_str!("../openings/a.tsv"),
    include_str!("../openings/b.tsv"),
    include_str!("../openings/c.tsv"),
    include_str!("../openings/d.tsv"),
    include_str!("../openings/e.tsv"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    /// The code in the Encyclopaedia of Chess Openings, such as "C50".
    pub eco: &'static str,
    pub name: &'static str,
}

/// Every position on the way through a named line, and the name of those where
/// a line ends.
static BOOK: LazyLock<HashMap<Zobrist64, Option<Opening>>> = LazyLock::new(load);

/// Reads the bundled data, which otherwise happens on the first lookup.
pub fn preload() {
    LazyLock::force(&BOOK);
}

/// Whether `position` is part of any known opening line. The initial position
/// is not counted, as no move led to it.
pub fn contains(position: &Chess) -> bool {
    BOOK.contains_key(&key(position))
}

/// The opening whose line ends in exactly this position.
pub fn opening_at(position: &Chess) -> Option<Opening> {
    BOOK.get(&key(position)).copied().flatten()
}

/// The opening of a game that went through `positions`, given latest first:
/// the last of them to have a name, so that it stays known after leaving book.
pub fn opening_of<'a>(positions: impl IntoIterator<Item = &'a Chess>) -> Option<Opening> {
    positions.into_iter().find_map(opening_at)
}

fn key(position: &Chess) -> Zobrist64 {
    position.zobrist_hash(EnPassantMode::Legal)
}

/// The columns of every row: ECO code, name, and moves.
fn rows() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    DATA.iter()
        // Each file starts with a line of column names.
        .flat_map(|file| file.lines().skip(1))
        .filter_map(|line| {
            let mut columns = line.split('\t');
            Some((columns.next()?, columns.next()?, columns.next()?))
        })
}

/// The positions after each move of `pgn`, or `None` if one cannot be played.
fn replay(pgn: &str) -> Option<Vec<Chess>> {
    let mut position = Chess::default();
    pgn.split_whitespace()
        // Move numbers, as in "1.".
        .filter(|word| !word.ends_with('.'))
        .map(|word| {
            let mv = word.parse::<San>().ok()?.to_move(&position).ok()?;
            position.play_unchecked(mv);
            Some(position.clone())
        })
        .collect()
}

fn load() -> HashMap<Zobrist64, Option<Opening>> {
    let mut book = HashMap::new();
    for (eco, name, pgn) in rows() {
        let Some(positions) = replay(pgn) else {
            continue;
        };
        for position in &positions {
            book.entry(key(position)).or_insert(None);
        }
        if let Some(last) = positions.last() {
            book.insert(key(last), Some(Opening { eco, name }));
        }
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(moves: &str) -> Chess {
        replay(moves).expect("legal moves").pop().expect("a move")
    }

    #[test]
    fn every_bundled_line_is_readable() {
        assert!(rows().count() > 3000);
        for (eco, name, pgn) in rows() {
            assert!(replay(pgn).is_some(), "{eco} {name}: {pgn}");
        }
    }

    #[test]
    fn names_an_opening() {
        let opening = opening_at(&after("e4 e5 Nf3 Nc6 Bc4")).unwrap();
        assert_eq!((opening.eco, opening.name), ("C50", "Italian Game"));
    }

    #[test]
    fn recognises_transpositions() {
        let usual = after("d4 d5 c4 e6");
        let transposed = after("c4 e6 d4 d5");
        let opening = opening_at(&transposed).unwrap();
        assert!(opening.name.starts_with("Queen's Gambit Declined"));
        assert_eq!(opening_at(&usual), Some(opening));
    }

    #[test]
    fn keeps_the_name_after_leaving_book() {
        let positions = replay("e4 e5 Nf3 Nc6 Bc4 a5 h4 a4 h5 a3").unwrap();
        assert!(!contains(positions.last().unwrap()));
        let opening = opening_of(positions.iter().rev()).unwrap();
        assert!(opening.name.starts_with("Italian Game"));
    }

    #[test]
    fn the_initial_position_is_not_in_book() {
        assert!(!contains(&Chess::default()));
        assert_eq!(opening_of([&Chess::default()]), None);
    }
}
