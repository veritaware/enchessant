mod analysis;
mod app;
mod assets;
mod board;
mod review;
mod theme;

// `#[gpui::test]` expands to paths under `gpui`.
#[cfg(test)]
extern crate gpui_kit as gpui;

use enchessant_core::{book, engine::Engine, store::Store};
use gpui_kit::*;

fn main() {
    // An optional first argument is a FEN string or the path of a PGN file.
    let argument = std::env::args_os().nth(1);

    // Reading the opening book takes a moment, so get it ready beside the UI.
    std::thread::spawn(book::preload);

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            app::bind_keys(cx);

            // The application has a single window, so closing it quits.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1060.), px(820.)), cx)),
                window_min_size: Some(size(px(700.), px(480.))),
                app_id: Some("enchessant".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Enchessant");
                let engine = Some(Engine::locate());
                // Without a database the application works, but forgets.
                let store = Store::default_path().and_then(|path| match Store::open(&path) {
                    Ok(store) => Some(store),
                    Err(error) => {
                        eprintln!("Could not open {}: {error}", path.display());
                        None
                    }
                });
                cx.new(|cx| app::MainView::new(argument, engine, store, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
