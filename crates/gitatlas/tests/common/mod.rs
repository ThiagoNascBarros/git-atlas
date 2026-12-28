//! GitAtlas's window without a screen.
//!
//! With `GITATLAS_SHOTS=folder`, each `shot` saves a PNG drawn by the real renderer.
#![expect(clippy::unwrap_used, reason = "test helpers")]

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use gitatlas::{assets::Assets, workspace::Workspace};
use gitatlas_core::vcs::git::Git;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, HeadlessAppContext, Window,
    component::{Root, Theme, ThemeMode},
    px, size,
    test::TestWindowExt as _,
};

pub struct Ui {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pub workspace: Entity<Workspace>,
    shots: Option<PathBuf>,
}

impl Ui {
    pub fn open(git: Git) -> Self {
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
        let mut workspace = None;
        let window = cx
            .open_window(size(px(1440.), px(900.)), |window, cx| {
                let view = cx.new(|cx| Workspace::new(git, window, cx));
                workspace = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            })
            .unwrap();
        let mut ui = Self { cx, window: window.into(), workspace: workspace.unwrap(), shots };
        ui.settle();
        ui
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
        for (mode, suffix) in [(ThemeMode::Light, "claro"), (ThemeMode::Dark, "escuro")] {
            self.with(|window, cx| Theme::change(mode, Some(window), cx));
            self.settle();
            let image = self.cx.capture_screenshot(self.window).unwrap();
            image.save(dir.join(format!("{name}-{suffix}.png"))).unwrap();
        }
    }
}
