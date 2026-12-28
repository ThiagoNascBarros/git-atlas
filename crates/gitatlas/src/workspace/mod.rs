//! Wiring: carries screen events to the backend and its answers back.

use gitatlas_core::vcs::git::Git;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window,
    component::{ActiveTheme as _, TitleBar, v_flex},
    div,
};

use crate::{theme::ui, views::start::StartView};

pub struct Workspace {
    start: Entity<StartView>,
}

impl Workspace {
    pub fn new(git: Git, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let start = cx.new(|_| StartView::new());
        let version = cx.background_spawn(async move { git.version() });
        cx.spawn({
            let start = start.downgrade();
            async move |_, cx| {
                let status = version.await.into();
                // The window may be gone by now.
                start.update(cx, |start, cx| start.set_git(status, cx)).ok();
            }
        })
        .detach();
        Self { start }
    }

    pub fn start(&self) -> &Entity<StartView> {
        &self.start
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_size(ui(13.))
            .child(TitleBar::new().child("GitAtlas"))
            .child(div().flex_1().min_h_0().child(self.start.clone()))
    }
}
