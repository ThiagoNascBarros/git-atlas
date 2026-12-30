use gitatlas::{assets::Assets, workspace::Workspace};
use gitatlas_core::{
    config::{AppDirs, Startup},
    vcs::git::{Git, SOCKET, ask},
};
use gpui_kit::{
    AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowDecorations, WindowOptions,
    component::TitleBar, px, size,
};

fn main() {
    let argument = std::env::args_os().nth(1);
    if let (Some(socket), Some(question)) = (std::env::var_os(SOCKET), &argument) {
        // Git or SSH ran the app to ask something: the open window answers.
        match ask(socket.as_ref(), &question.to_string_lossy()) {
            Some(answer) => println!("{answer}"),
            None => std::process::exit(1),
        }
        return;
    }
    match argument.as_ref().and_then(|argument| argument.to_str()) {
        Some("--version" | "-V") => {
            println!("GitAtlas {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            println!("Uso: gitatlas [caminho]\n\nAbre o repositório que contém o caminho.");
            return;
        }
        _ => {}
    }
    let Some(dirs) = AppDirs::from_env() else {
        eprintln!("O GitAtlas não encontrou a sua pasta pessoal: defina a variável HOME.");
        std::process::exit(1);
    };
    let mut startup = Startup::load(dirs);
    startup.program = std::env::current_exe().ok();
    // The app goes on after the terminal that started it changes folder.
    startup.open = argument.map(|path| std::path::absolute(&path).unwrap_or(path.into()));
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
