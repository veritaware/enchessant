//! Catppuccin Mocha for the widgets, plus the colours GPUI Kit has no name for.

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Rgba, rgb, rgba};

const THEMES: &str = include_str!("../../../assets/themes/catppuccin.json");
const MOCHA: &str = "Catppuccin Mocha";

// Same values as res/board.svg.
pub fn light_square() -> Rgba {
    rgb(0xcdd6f4)
}

pub fn dark_square() -> Rgba {
    rgb(0x9399b2)
}

/// Marks the last move and the piece being dragged. Mocha yellow.
pub fn highlight() -> Rgba {
    rgba(0xf9e2af99)
}

/// Legal destinations of the dragged piece. Mocha crust.
pub fn target() -> Rgba {
    rgba(0x11111b55)
}

/// Mocha green.
pub fn arrow() -> Rgba {
    rgba(0xa6e3a1d9)
}

// The two sides of the evaluation bar: Mocha text and surface1.
pub fn white_side() -> Rgba {
    rgb(0xcdd6f4)
}

pub fn black_side() -> Rgba {
    rgb(0x45475a)
}

pub fn init(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(THEMES)
        .expect("bundled theme file is valid");
    let mocha = registry
        .themes()
        .get(MOCHA)
        .cloned()
        .expect("bundled theme file contains Mocha");

    Theme::global_mut(cx).dark_theme = mocha;
    Theme::change(ThemeMode::Dark, None, cx);
}
