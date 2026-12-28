use gitatlas::{assets::Assets, workspace::Workspace};
use gitatlas_core::{
    config::{AppDirs, Startup},
    vcs::git::Git,
};
use gpui_kit::{
    AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowDecorations, WindowOptions,
    component::TitleBar, px, size,
};

fn main() {
    if std::env::args_os().nth(1).is_some_and(|argument| argument == "--version") {
        println!("GitAtlas {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let Some(dirs) = AppDirs::from_env() else {
        eprintln!("O GitAtlas não encontrou a sua pasta pessoal: defina a variável HOME.");
        std::process::exit(1);
    };
    let startup = Startup::load(dirs);
    gpui_kit::application().with_assets(Assets).run(move |cx| {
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
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| Workspace::new(startup, Git::default(), window, cx))
        })
        .detach_and_log_err(cx);
    });
}
