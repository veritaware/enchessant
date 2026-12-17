//! Assets compiled into the binary, on top of the icons GPUI Kit bundles.

use std::borrow::Cow;

use enchessant_core::classify::MoveClass;
use gpui_kit::{AssetSource, SharedString};

macro_rules! pieces {
    ($($name:literal),*) => {
        &[$((
            concat!("pieces/", $name, ".svg"),
            include_bytes!(concat!("../../../res/", $name, ".svg")),
        )),*]
    };
}

const PIECES: &[(&str, &[u8])] = pieces!(
    "wp", "wn", "wb", "wr", "wq", "wk", "bp", "bn", "bb", "br", "bq", "bk"
);

macro_rules! move_icons {
    ($($name:literal),*) => {
        &[$((
            concat!("moves/", $name, ".svg"),
            include_bytes!(concat!("../../../res/m_", $name, ".svg")),
        )),*]
    };
}

const MOVE_ICONS: &[(&str, &[u8])] = move_icons!(
    "brilliant",
    "great",
    "best",
    "excellent",
    "good",
    "book",
    "inaccuracy",
    "mistake",
    "miss",
    "blunder",
    "forced"
);

/// The asset path of the icon for a class of move.
pub fn move_icon(class: MoveClass) -> SharedString {
    let name = match class {
        MoveClass::Brilliant => "brilliant",
        MoveClass::Great => "great",
        MoveClass::Best => "best",
        MoveClass::Excellent => "excellent",
        MoveClass::Good => "good",
        MoveClass::Book => "book",
        MoveClass::Inaccuracy => "inaccuracy",
        MoveClass::Mistake => "mistake",
        MoveClass::Miss => "miss",
        MoveClass::Blunder => "blunder",
        MoveClass::Forced => "forced",
    };
    format!("moves/{name}.svg").into()
}

fn bundled() -> impl Iterator<Item = &'static (&'static str, &'static [u8])> {
    PIECES.iter().chain(MOVE_ICONS)
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match bundled().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(*bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut names = gpui_kit::assets::Assets.list(path)?;
        names.extend(
            bundled()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| (*name).into()),
        );
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_move_icon_is_bundled() {
        use MoveClass::*;
        for class in [
            Brilliant, Great, Best, Excellent, Good, Book, Inaccuracy, Mistake, Miss, Blunder,
            Forced,
        ] {
            assert!(
                Assets.load(&move_icon(class)).unwrap().is_some(),
                "{class:?}"
            );
        }
    }
}
