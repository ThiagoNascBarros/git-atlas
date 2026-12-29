//! What a hook says while a commit waits for it, in a corner of the window.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _,
    component::{
        ActiveTheme as _, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    theme::{colors, ui},
    views::motion::working,
};

/// The end is what matters. If the hook says no, all of it shows.
const LINES: usize = 6;
/// Most hooks are over before anyone could read this.
const PATIENCE: Duration = Duration::from_millis(500);

pub(super) struct RunningHook {
    name: String,
    since: Instant,
    lines: VecDeque<String>,
    _ticking: Task<()>,
}

impl RepositoryView {
    /// `None` when it ended.
    pub fn set_hook(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.hook = name.map(|name| {
            let ticking = cx.spawn(async move |this, cx| {
                let mut pause = PATIENCE;
                loop {
                    cx.background_executor().timer(pause).await;
                    pause = Duration::from_secs(1);
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            });
            let (since, lines) = (Instant::now(), VecDeque::new());
            RunningHook { name, since, lines, _ticking: ticking }
        });
        cx.notify();
    }

    pub fn hook_said(&mut self, line: String, cx: &mut Context<Self>) {
        if let Some(hook) = &mut self.hook {
            hook.lines.push_back(line);
            if hook.lines.len() > LINES {
                hook.lines.pop_front();
            }
            cx.notify();
        }
    }

    pub(super) fn render_hook(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hook = self.hook.as_ref().filter(|hook| hook.since.elapsed() >= PATIENCE)?;
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let running = format!("Rodando {}", hook.name);
        let title = h_flex()
            .gap(ui(8.))
            .child(div().text_color(colors.accent).child(working("hook-working", 16., cx)))
            .child(
                div()
                    .flex_1()
                    .font_semibold()
                    .child(format!("{running}, {} s", hook.since.elapsed().as_secs())),
            )
            .child(
                Button::new("stop-hook")
                    .ghost()
                    .small()
                    .label("Cancelar")
                    .accessibility_label("Parar o hook")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::StopHook))),
            );
        let said = hook.lines.iter().cloned().collect::<Vec<_>>().join("\n");
        let said = (!said.is_empty()).then(|| {
            let said = SharedString::from(said);
            div()
                .id("hook-output")
                .role(Role::Log)
                .aria_label(said.clone())
                .p(ui(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.editor)
                .font_family(mono)
                .text_size(ui(12.))
                .child(said)
                .test_support()
        });
        let popover = v_flex()
            .id("hook")
            .role(Role::Status)
            .aria_label(running)
            .absolute()
            .right(ui(16.))
            .bottom(ui(40.))
            .w(ui(440.))
            .p(ui(14.))
            .gap(ui(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .shadow_lg()
            .occlude()
            .child(title)
            .when_some(said, |popover, said| popover.child(said))
            .test_support();
        Some(popover.into_any_element())
    }
}
