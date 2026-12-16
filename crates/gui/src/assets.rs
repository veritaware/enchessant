//! Assets compiled into the binary, on top of the icons GPUI Kit bundles.

use std::borrow::Cow;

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

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match PIECES.iter().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(*bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut names = gpui_kit::assets::Assets.list(path)?;
        names.extend(
            PIECES
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| (*name).into()),
        );
        Ok(names)
    }
}
