use gitatlas::{assets::Assets, workspace::Workspace};
use gitatlas_core::vcs::git::Git;
use gpui_kit::{
    AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowDecorations, WindowOptions,
    component::TitleBar, px, size,
};

fn main() {
    if std::env::args_os().nth(1).is_some_and(|argument| argument == "--version") {
        println!("GitAtlas {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    gpui_kit::application().with_assets(Assets).run(|cx| {
        if let Err(error) = gitatlas::init(cx) {
            eprintln!("O GitAtlas não conseguiu iniciar: {error:#}");
            return cx.quit();
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(900.), px(600.))),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("gitatlas".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Workspace::new(Git::default(), window, cx))
        })
        .detach_and_log_err(cx);
    });
}
