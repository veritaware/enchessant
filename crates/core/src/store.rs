//! A SQLite file holding imported games and what the engine made of their
//! positions, so that neither is worked out twice.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use shakmaty::{CastlingMode, Chess, Color, uci::UciMove};

use crate::{
    engine::{Line, Score},
    game::{Game, Headers, Ply},
    review::Eval,
};

pub use rusqlite::Error;

pub type Result<T> = std::result::Result<T, Error>;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS games (
        id        INTEGER PRIMARY KEY,
        -- Identifies the game, so that importing it again changes nothing.
        key       TEXT NOT NULL UNIQUE,
        start_fen TEXT NOT NULL,
        moves     TEXT NOT NULL,
        white     TEXT,
        black     TEXT,
        white_elo TEXT,
        black_elo TEXT,
        result    TEXT,
        event     TEXT,
        date      TEXT
    );
    -- The deepest evaluation of each position, whichever game it came from.
    CREATE TABLE IF NOT EXISTS evals (
        position     TEXT PRIMARY KEY,
        depth        INTEGER NOT NULL,
        centipawns   INTEGER,
        mate_winner  INTEGER,
        mate_moves   INTEGER,
        moves        TEXT NOT NULL,
        -- The score of the second best move, as written by `write_score`.
        second       TEXT
    );
";

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Where the application keeps its data, if the system has such a place.
    pub fn default_path() -> Option<PathBuf> {
        Some(dirs::data_dir()?.join("enchessant").join("enchessant.db"))
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            // A missing folder shows up as an error from `open` below.
            std::fs::create_dir_all(folder).ok();
        }
        Self::with(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(connection: Connection) -> Result<Self> {
        connection.execute_batch(SCHEMA)?;
        // Databases from before second moves were kept lack the column.
        if !connection.column_exists(None, "evals", "second")? {
            connection.execute("ALTER TABLE evals ADD COLUMN second TEXT", [])?;
        }
        Ok(Self { connection })
    }

    /// The evaluation of `position`, if one at least `min_depth` deep is kept.
    pub fn eval(&self, position: &Chess, min_depth: u32) -> Result<Option<Eval>> {
        self.connection
            .query_row(
                "SELECT depth, centipawns, mate_winner, mate_moves, moves, second
                 FROM evals WHERE position = ?1 AND depth >= ?2",
                params![position_key(position), min_depth],
                |row| {
                    let score = match row.get::<_, Option<i32>>(1)? {
                        Some(cp) => Score::Centipawns(cp),
                        None => Score::Mate {
                            winner: if row.get::<_, bool>(2)? {
                                Color::White
                            } else {
                                Color::Black
                            },
                            moves: row.get(3)?,
                        },
                    };
                    let moves: String = row.get(4)?;
                    let second: Option<String> = row.get(5)?;
                    Ok(Eval {
                        line: Line {
                            rank: 1,
                            depth: row.get(0)?,
                            score,
                            moves: moves.split_whitespace().map(str::to_owned).collect(),
                        },
                        second: second.as_deref().and_then(read_score),
                    })
                },
            )
            .optional()
    }

    /// Keeps `eval` unless something deeper, or as deep and as complete, is
    /// already kept.
    pub fn save_eval(&self, position: &Chess, eval: &Eval) -> Result<()> {
        let line = &eval.line;
        let (centipawns, winner, mate_moves) = match line.score {
            Score::Centipawns(cp) => (Some(cp), None, None),
            Score::Mate { winner, moves } => (None, Some(winner == Color::White), Some(moves)),
        };
        self.connection.execute(
            "INSERT INTO evals (position, depth, centipawns, mate_winner, mate_moves, moves, second)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (position) DO UPDATE SET
                 depth = excluded.depth,
                 centipawns = excluded.centipawns,
                 mate_winner = excluded.mate_winner,
                 mate_moves = excluded.mate_moves,
                 moves = excluded.moves,
                 second = excluded.second
             WHERE excluded.depth > evals.depth
                 OR excluded.depth = evals.depth AND evals.second IS NULL",
            params![
                position_key(position),
                line.depth,
                centipawns,
                winner,
                mate_moves,
                line.moves.join(" "),
                eval.second.map(write_score)
            ],
        )?;
        Ok(())
    }

    /// Keeps `game`, unless it is already kept.
    pub fn save_game(&self, game: &Game) -> Result<()> {
        let start = crate::to_fen(&game.start);
        let moves = game
            .plies
            .iter()
            .map(|ply| ply.mv.to_uci(CastlingMode::Standard).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let h = &game.headers;
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let key = [
            &start,
            &moves,
            &text(&h.white),
            &text(&h.black),
            &text(&h.event),
            &text(&h.date),
        ]
        .map(String::as_str)
        .join("\n");
        self.connection.execute(
            "INSERT OR IGNORE INTO games
                 (key, start_fen, moves, white, black, white_elo, black_elo, result, event, date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                key,
                start,
                moves,
                h.white,
                h.black,
                h.white_elo,
                h.black_elo,
                h.result,
                h.event,
                h.date
            ],
        )?;
        Ok(())
    }

    /// The kept games, oldest first. A game that cannot be replayed is left out.
    pub fn games(&self) -> Result<Vec<Game>> {
        let mut statement = self.connection.prepare(
            "SELECT start_fen, moves, white, black, white_elo, black_elo, result, event, date
             FROM games ORDER BY id",
        )?;
        let games = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    Headers {
                        white: row.get(2)?,
                        black: row.get(3)?,
                        white_elo: row.get(4)?,
                        black_elo: row.get(5)?,
                        result: row.get(6)?,
                        event: row.get(7)?,
                        date: row.get(8)?,
                    },
                ))
            })?
            .collect::<Result<Vec<_>>>()?;
        Ok(games
            .into_iter()
            .filter_map(|(start, moves, headers)| replay(&start, &moves, headers))
            .collect())
    }
}

fn replay(start: &str, moves: &str, headers: Headers) -> Option<Game> {
    let start = crate::parse_fen(start).ok()?;
    let mut game = Game::from_position(start);
    game.headers = headers;
    let mut position = game.start.clone();
    for text in moves.split_whitespace() {
        let mv = text.parse::<UciMove>().ok()?.to_move(&position).ok()?;
        let ply = Ply::new(&position, mv);
        position = ply.position.clone();
        game.plies.push(ply);
    }
    Some(game)
}

fn write_score(score: Score) -> String {
    match score {
        Score::Centipawns(cp) => format!("cp {cp}"),
        Score::Mate { winner, moves } => format!("mate {} {moves}", winner.char()),
    }
}

fn read_score(text: &str) -> Option<Score> {
    let mut words = text.split(' ');
    match words.next()? {
        "cp" => Some(Score::Centipawns(words.next()?.parse().ok()?)),
        "mate" => Some(Score::Mate {
            winner: Color::from_char(words.next()?.chars().next()?)?,
            moves: words.next()?.parse().ok()?,
        }),
        _ => None,
    }
}

/// The FEN without its move counters, which do not change the evaluation.
fn position_key(position: &Chess) -> String {
    let fen = crate::to_fen(position);
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(depth: u32, score: Score) -> Eval {
        Eval {
            line: Line {
                rank: 1,
                depth,
                score,
                moves: vec!["e2e4".into(), "e7e5".into()],
            },
            second: Some(Score::Mate {
                winner: Color::Black,
                moves: 7,
            }),
        }
    }

    #[test]
    fn keeps_the_deepest_evaluation() {
        let store = Store::in_memory().unwrap();
        let start = Chess::default();
        assert_eq!(store.eval(&start, 1).unwrap(), None);

        store
            .save_eval(&start, &line(12, Score::Centipawns(25)))
            .unwrap();
        store
            .save_eval(&start, &line(8, Score::Centipawns(99)))
            .unwrap();
        assert_eq!(
            store.eval(&start, 12).unwrap(),
            Some(line(12, Score::Centipawns(25)))
        );
        // Too shallow for what was asked.
        assert_eq!(store.eval(&start, 13).unwrap(), None);

        let mate = Score::Mate {
            winner: Color::Black,
            moves: 3,
        };
        store.save_eval(&start, &line(20, mate)).unwrap();
        assert_eq!(store.eval(&start, 13).unwrap(), Some(line(20, mate)));
    }

    #[test]
    fn older_databases_gain_the_second_move() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE evals (position TEXT PRIMARY KEY, depth INTEGER NOT NULL,
                     centipawns INTEGER, mate_winner INTEGER, mate_moves INTEGER,
                     moves TEXT NOT NULL);",
            )
            .unwrap();
        let store = Store::with(connection).unwrap();
        let start = Chess::default();
        let complete = line(20, Score::Centipawns(3));
        let old = Eval {
            second: None,
            ..complete.clone()
        };
        store.save_eval(&start, &old).unwrap();
        // As deep, but saying more.
        store.save_eval(&start, &complete).unwrap();
        assert_eq!(store.eval(&start, 20).unwrap(), Some(complete));
    }

    #[test]
    fn move_counters_do_not_matter() {
        let store = Store::in_memory().unwrap();
        let a = crate::parse_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1").unwrap();
        let b = crate::parse_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 7 30").unwrap();
        store.save_eval(&a, &line(5, Score::Centipawns(1))).unwrap();
        assert!(store.eval(&b, 5).unwrap().is_some());
    }

    #[test]
    fn games_come_back_once() {
        let store = Store::in_memory().unwrap();
        let pgn = b"[White \"Alice\"]\n[Black \"Bob\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n";
        let first = crate::pgn::parse_pgn(pgn).remove(0).unwrap();
        store.save_game(&first).unwrap();
        store.save_game(&first).unwrap();

        let kept = store.games().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].headers, first.headers);
        assert_eq!(kept[0].plies.len(), first.plies.len());
        assert_eq!(
            crate::to_fen(kept[0].position_after(kept[0].plies.len())),
            crate::to_fen(first.position_after(first.plies.len()))
        );
    }
}
