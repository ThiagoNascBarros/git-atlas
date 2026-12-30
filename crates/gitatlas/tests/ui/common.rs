//! GitAtlas's window without a screen.
//!
//! With `GITATLAS_SHOTS=folder`, each `shot` saves a PNG drawn by the real renderer.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use gitatlas::{
    assets::Assets,
    theme,
    views::repository::{RepositoryView, history::HistoryView},
    workspace::Workspace,
};
use gitatlas_core::{
    accounts,
    config::{AppDirs, AutoFetch, Startup, ThemeChoice},
    vcs::git::{Git, testing::Sandbox},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, HeadlessAppContext, Modifiers,
    MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Window,
    component::Root,
    point, px, size,
    test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _},
};

const WIDTH: f32 = 1440.;

pub struct Ui {
    pub cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pub workspace: Entity<Workspace>,
    pub dirs: AppDirs,
    shots: Option<PathBuf>,
    dir: tempfile::TempDir,
}

/// What still runs in the window would go on watching its repositories until all the tests end, and
/// the system only lets a program watch so many.
impl Drop for Ui {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.workspace.clone().update(&mut self.cx, |workspace, cx| workspace.close_all(cx));
            self.cx.run_until_parked();
        }
    }
}

#[allow(dead_code, reason = "helpers for the tests to come")]
impl Ui {
    pub fn new() -> Self {
        Self::open(tempfile::tempdir().unwrap(), Git::default(), WIDTH)
    }

    /// With a repository of one commit open.
    pub fn with_repository() -> (Self, Sandbox) {
        Self::with_repository_in(WIDTH)
    }

    pub fn with_repository_in(width: f32) -> (Self, Sandbox) {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Início");
        let mut ui = Self::open(tempfile::tempdir().unwrap(), Git::default(), width);
        ui.open_folder(sandbox.path());
        (ui, sandbox)
    }

    /// Closes the window and opens another, as if the app had been closed and opened again.
    pub fn reopen(mut self) -> Self {
        self.settle();
        let dir = std::mem::replace(&mut self.dir, tempfile::tempdir().unwrap());
        drop(self);
        Self::open(dir, Git::default(), WIDTH)
    }

    pub fn open(dir: tempfile::TempDir, git: Git, width: f32) -> Self {
        Self::open_with(dir, git, width, |_| {})
    }

    pub fn open_with(
        dir: tempfile::TempDir,
        git: Git,
        width: f32,
        change: impl FnOnce(&mut Startup),
    ) -> Self {
        let shots = std::env::var_os("GITATLAS_SHOTS").map(PathBuf::from);
        let draws = shots.is_some();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("Inter")),
            Arc::new(Assets),
            move || match draws {
                true => gpui_kit::platform::current_headless_renderer(),
                false => Ok(None),
            },
        );
        cx.allow_parking();
        cx.update(gitatlas::init).unwrap();
        let dirs = AppDirs::inside(dir.path());
        let mut startup = Startup::load(dirs.clone());
        // It would bring things before the tests ask for them.
        startup.settings.auto_fetch = AutoFetch::Never;
        // Not the keys and the configuration of who runs the tests.
        startup.computer = accounts::testing::computer(&dirs.home);
        startup.program = Some(env!("CARGO_BIN_EXE_gitatlas").into());
        change(&mut startup);
        let mut workspace = None;
        let window = cx
            .open_window(size(px(width), px(900.)), |window, cx| {
                let view = cx.new(|cx| Workspace::new(startup, git, window, cx));
                workspace = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            })
            .unwrap();
        let mut ui =
            Self { cx, window: window.into(), workspace: workspace.unwrap(), dirs, shots, dir };
        // It goes by the clock of the computer: a click would land where a message was, on its way in.
        ui.with(|_, cx| cx.set_reduce_motion(true));
        ui.settle();
        ui
    }

    /// Opens this folder, as choosing it in the dialog does.
    pub fn open_folder(&mut self, folder: &Path) {
        let (workspace, folder) = (self.workspace.clone(), folder.to_path_buf());
        self.with(|window, cx| workspace.update(cx, |it, cx| it.open(folder, window, cx)));
        self.settle();
    }

    /// A repository with this name inside the home of the window, made the first time.
    pub fn repository_folder(&self, name: &str) -> PathBuf {
        let folder = self.dirs.home.join("Projetos").join(name);
        fs::create_dir_all(&folder).unwrap();
        let mut git = std::process::Command::new("git");
        let made = git.args(["init", "-q", "-b", "main"]).arg(&folder).stderr(Stdio::null());
        assert!(made.status().unwrap().success());
        folder
    }

    pub fn repository(&mut self) -> Option<Entity<RepositoryView>> {
        let workspace = self.workspace.clone();
        self.with(|_, cx| workspace.read(cx).repository(cx).cloned())
    }

    pub fn history(&mut self) -> Entity<HistoryView> {
        let repository = self.repository().unwrap();
        self.with(|_, cx| repository.read(cx).history().clone())
    }

    /// The temporary folder everything of this window is in.
    pub fn folder(&self) -> &Path {
        self.dir.path()
    }

    /// Clicks the element with this accessible name.
    pub fn click(&mut self, label: &str) {
        self.click_times(label, 1, Modifiers::default());
    }

    pub fn double_click(&mut self, label: &str) {
        self.click_times(label, 2, Modifiers::default());
    }

    pub fn click_with(&mut self, label: &str, modifiers: Modifiers) {
        self.click_times(label, 1, modifiers);
    }

    /// Where it is once it stops. Messages slide in by the clock of the computer, and a click would
    /// land where the button was.
    fn place_of(&mut self, label: &str) -> Point<Pixels> {
        let mut last = self.bounds(label);
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(20));
            self.with(|window, cx| window.render_frame(cx));
            let now = self.bounds(label);
            if now == last {
                break;
            }
            last = now;
        }
        last.center()
    }

    fn click_times(&mut self, label: &str, times: usize, modifiers: Modifiers) {
        let position = self.place_of(label);
        self.with(|window, cx| {
            let button = MouseButton::Left;
            window.pointer_move(position, None, cx);
            for click_count in 1..=times {
                let down = MouseDownEvent {
                    button,
                    position,
                    click_count,
                    modifiers,
                    ..Default::default()
                };
                let up = MouseUpEvent { button, position, click_count, modifiers };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
                window.dispatch_event(PlatformInput::MouseUp(up), cx);
            }
        });
        self.settle();
    }

    pub fn right_click(&mut self, label: &str) {
        let position = self.place_of(label);
        self.with(|window, cx| {
            let button = MouseButton::Right;
            window.pointer_move(position, None, cx);
            let down = MouseDownEvent { button, position, click_count: 1, ..Default::default() };
            let up = MouseUpEvent { button, position, click_count: 1, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        });
        self.settle();
    }

    /// Presses, moves and lets go, like someone dragging the edge of a panel.
    pub fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.take(from, to);
        self.let_go(to);
    }

    /// Presses and moves, and does not let go.
    pub fn take(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let button = MouseButton::Left;
        self.with(|window, cx| {
            window.pointer_move(from, None, cx);
            let down =
                MouseDownEvent { button, position: from, click_count: 1, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
        });
        for step in 1..=4 {
            let part = step as f32 / 4.;
            let position = point(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part);
            self.with(|window, cx| {
                window.pointer_move(position, Some(button), cx);
                window.render_frame(cx);
            });
        }
    }

    pub fn let_go(&mut self, to: Point<Pixels>) {
        self.with(|window, cx| {
            let button = MouseButton::Left;
            let up = MouseUpEvent { button, position: to, click_count: 1, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        });
        self.settle();
    }

    /// Presses keys; a space separates the keys of a chord.
    pub fn press(&mut self, keys: &str) {
        self.with(|window, cx| keys.split(' ').for_each(|key| window.press(key, cx)));
        self.settle();
    }

    /// Types where the focus is.
    pub fn type_text(&mut self, text: &str) {
        self.with(|window, cx| window.input(text, cx));
        self.settle();
    }

    /// Replaces all of the field's text.
    pub fn fill(&mut self, id: &'static str, text: &str) {
        self.with(|window, cx| {
            window.click(id, cx);
            window.press("ctrl-a", cx);
            window.input(text, cx);
        });
        self.settle();
    }

    pub fn shows(&mut self, label: &str) -> bool {
        self.with(|window, _| !window.find_all_by_label(label).is_empty())
    }

    pub fn bounds(&mut self, label: &str) -> Bounds<Pixels> {
        self.with(|window, _| window.find_by_label(label).bounds())
    }

    /// Waits for something that depends on another process. Fails after half a minute.
    pub fn wait_until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for _ in 0..300 {
            self.settle();
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.shot("falhou");
        panic!("não aconteceu a tempo: {what}");
    }

    /// Lets tasks finish and draws the result.
    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(250));
            self.cx.run_until_parked();
            self.with(|window, cx| window.render_frame(cx));
        }
    }

    pub fn with<R>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.update_window(self.window, |_, window, cx| act(window, cx)).unwrap()
    }

    /// Saves the window in the light and in the dark theme.
    pub fn shot(&mut self, name: &str) {
        let Some(dir) = self.shots.clone() else { return };
        fs::create_dir_all(&dir).unwrap();
        for (theme, suffix) in [(ThemeChoice::Light, "claro"), (ThemeChoice::Dark, "escuro")] {
            self.with(|window, cx| theme::apply(theme, window, cx));
            self.settle();
            let image = self.cx.capture_screenshot(self.window).unwrap();
            image.save(dir.join(format!("{name}-{suffix}.png"))).unwrap();
        }
    }
}
