//! Reading games from PGN. Variations, comments and annotations are skipped.

use std::{io, ops::ControlFlow};

use pgn_reader::{RawTag, Reader, SanPlus, Visitor};

use crate::{
    game::{Game, Headers, Ply},
    parse_fen,
};

/// Why a game could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgnError(pub String);

impl std::fmt::Display for PgnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PgnError {}

/// Reads every game in `input`. A broken game does not affect the others.
pub fn parse_pgn(input: &[u8]) -> Vec<Result<Game, PgnError>> {
    let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    let mut reader = Reader::new(input);
    let mut games = Vec::new();
    loop {
        match reader.read_game(&mut Importer) {
            // Stray text reads as a game with nothing in it.
            Ok(Some(Ok(game))) if game.plies.is_empty() && game.headers == Headers::default() => {}
            Ok(Some(game)) => games.push(game),
            Ok(None) => return games,
            Err(error) => {
                games.push(Err(read_error(error)));
                return games;
            }
        }
    }
}

fn read_error(error: io::Error) -> PgnError {
    PgnError(error.to_string())
}

#[derive(Default)]
struct Tags {
    headers: Headers,
    fen: Option<String>,
    variant: Option<String>,
}

struct Importer;

impl Visitor for Importer {
    type Tags = Tags;
    type Movetext = Game;
    type Output = Result<Game, PgnError>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Tags> {
        ControlFlow::Continue(Tags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let value = value.decode_utf8_lossy().into_owned();
        // "?" stands for unknown.
        if value.is_empty() || value.chars().all(|c| matches!(c, '?' | '.')) {
            return ControlFlow::Continue(());
        }
        let headers = &mut tags.headers;
        let field = match name {
            b"White" => &mut headers.white,
            b"Black" => &mut headers.black,
            b"WhiteElo" => &mut headers.white_elo,
            b"BlackElo" => &mut headers.black_elo,
            b"Result" => &mut headers.result,
            b"Event" => &mut headers.event,
            b"Date" => &mut headers.date,
            b"FEN" => &mut tags.fen,
            b"Variant" => &mut tags.variant,
            _ => return ControlFlow::Continue(()),
        };
        *field = Some(value);
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Tags) -> ControlFlow<Self::Output, Game> {
        if let Some(variant) = tags.variant
            && !["standard", "from position"].contains(&variant.to_lowercase().as_str())
        {
            let error = PgnError(format!("the {variant} variant is not supported"));
            return ControlFlow::Break(Err(error));
        }
        let mut game = Game {
            headers: tags.headers,
            ..Game::default()
        };
        if let Some(fen) = tags.fen {
            match parse_fen(&fen) {
                Ok(start) => game.start = start,
                Err(error) => return ControlFlow::Break(Err(PgnError(error.to_string()))),
            }
        }
        ControlFlow::Continue(game)
    }

    fn san(&mut self, game: &mut Game, san: SanPlus) -> ControlFlow<Self::Output> {
        let index = game.plies.len();
        let before = game.position_after(index);
        match san.san.to_move(before) {
            Ok(mv) => {
                let ply = Ply::new(before, mv);
                game.plies.push(ply);
                ControlFlow::Continue(())
            }
            Err(_) => {
                let (number, color) = game.move_number(index);
                let dots = if color.is_white() { "." } else { "..." };
                let error = PgnError(format!("illegal move {number}{dots} {san}"));
                ControlFlow::Break(Err(error))
            }
        }
    }

    fn end_game(&mut self, game: Game) -> Self::Output {
        Ok(game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sans(game: &Game) -> Vec<String> {
        game.plies.iter().map(|ply| ply.san.to_string()).collect()
    }

    #[test]
    fn reads_headers_and_the_main_line() {
        let pgn = br#"[White "Alice"]
[Black "Bob"]
[WhiteElo "?"]

1. e4 {[%clk 0:03:00]} e5 (1... c5 2. Nf3) 2. Qh5 $2 Nc6 3. Bc4 Nf6?? 4. Qxf7# 1-0
"#;
        let game = parse_pgn(pgn).remove(0).unwrap();
        assert_eq!(game.headers.white.as_deref(), Some("Alice"));
        assert_eq!(game.headers.white_elo, None);
        assert_eq!(
            sans(&game),
            ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"]
        );
    }

    #[test]
    fn a_broken_game_does_not_hide_the_others() {
        let pgn = b"[White \"A\"]\n\n1. e4 Ke7 *\n\n[White \"B\"]\n\n1. d4 *\n";
        let games = parse_pgn(pgn);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].as_ref().unwrap_err().0, "illegal move 1... Ke7");
        assert_eq!(sans(games[1].as_ref().unwrap()), ["d4"]);
    }

    #[test]
    fn starts_from_the_fen_tag() {
        let pgn = b"[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n\n1. e4 *\n";
        let game = parse_pgn(pgn).remove(0).unwrap();
        assert_eq!(sans(&game), ["e4"]);
    }

    #[test]
    fn rejects_variants() {
        let pgn = b"[Variant \"Atomic\"]\n\n1. e4 *\n";
        assert!(parse_pgn(pgn)[0].is_err());
    }

    #[test]
    fn finds_no_games_in_empty_input() {
        assert!(parse_pgn(b"  \n").is_empty());
    }
}
