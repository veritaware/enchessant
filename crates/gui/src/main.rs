mod app;
mod assets;
mod board;
mod theme;

// `#[gpui::test]` expands to paths under `gpui`.
#[cfg(test)]
extern crate gpui_kit as gpui;

use gpui_kit::*;

fn main() {
    // An optional first argument is the FEN to open with.
    let fen = std::env::args()
        .nth(1)
        .unwrap_or_else(|| app::START_FEN.to_owned());

    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::init(cx);

            // The application has a single window, so closing it quits.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(720.), px(820.)), cx)),
                window_min_size: Some(size(px(360.), px(420.))),
                app_id: Some("enchessant".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Enchessant");
                cx.new(|cx| app::MainView::new(fen, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
