//! The commits that changed the file, or only some of its lines.

use std::ops::Range;

use gitatlas_core::vcs::git::{ChangeKind, FileRevision};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement as _, Role, ScrollStrategy, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, h_flex, menu::ContextMenuExt as _, scroll::ScrollableElement as _,
    },
    div,
    prelude::FluentBuilder as _,
    uniform_list,
};
use jiff::Timestamp;

use super::{FileEvent, FileView, menu, notice, version_of};
use crate::{
    text::ago,
    theme::{colors, ui},
    views::{avatar::avatar, widgets::empty},
};

const ROW: f32 = 32.;

impl FileView {
    /// What the list is showing. `None` while it is not read.
    pub fn listed(&self) -> Option<&[FileRevision]> {
        match &self.lines {
            Some((_, revisions)) => revisions.as_deref(),
            None => self.revisions.as_deref(),
        }
    }

    pub fn revision(&self) -> Option<&FileRevision> {
        self.listed()?.get(self.chosen?)
    }

    pub fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let revision = self.listed().and_then(|revisions| revisions.get(at)).cloned();
        if let Some(revision) = revision.filter(|_| self.chosen != Some(at)) {
            self.chosen = Some(at);
            cx.emit(FileEvent::Revision(Box::new(revision)));
            cx.notify();
        }
    }

    fn show_revision(&mut self, cx: &mut Context<Self>) {
        let revision = self.revision().filter(|it| it.change.kind != ChangeKind::Deleted);
        if let Some(version) = revision.map(version_of) {
            self.show_version(version, cx);
        }
    }

    fn on_history_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.listed().map_or(0, <[_]>::len).saturating_sub(1);
        let to = match (event.keystroke.key.as_str(), self.chosen) {
            ("up", at) => at.map_or(0, |at| at.saturating_sub(1)),
            ("down", at) => at.map_or(0, |at| (at + 1).min(last)),
            ("home", _) => 0,
            ("end", _) => last,
            ("enter", _) => {
                cx.stop_propagation();
                return self.show_revision(cx);
            }
            ("escape", _) => {
                cx.stop_propagation();
                return match self.lines.is_some() {
                    true => self.show_every_line(cx),
                    false => cx.emit(FileEvent::Close),
                };
            }
            _ => return,
        };
        cx.stop_propagation();
        self.choose(to, cx);
        self.history_scroll.scroll_to_item(to, ScrollStrategy::Nearest);
    }

    fn render_revision(&self, at: usize, now: Timestamp, cx: &mut Context<Self>) -> AnyElement {
        let Some(revision) = self.listed().and_then(|revisions| revisions.get(at)) else {
            return div().h(ui(ROW)).into_any_element();
        };
        let (colors, commit) = (colors(cx), &revision.commit);
        let is_chosen = self.chosen == Some(at);
        let mono = cx.theme().mono_font_family.clone();
        let original = revision.change.original.as_ref().map(|it| format!("Era {}", it.display()));
        let gone = (revision.change.kind == ChangeKind::Deleted).then(|| "Apagado".to_owned());
        let note = original.or(gone);
        let label = match &note {
            Some(note) => format!("Revisão: {}, {note}", commit.subject),
            None => format!("Revisão: {}", commit.subject),
        };
        let counts = revision.lines.map(|(added, removed)| {
            h_flex()
                .flex_none()
                .gap(ui(8.))
                .font_family(mono.clone())
                .child(div().text_color(colors.success).child(format!("+{added}")))
                .child(div().text_color(colors.danger).child(format!("-{removed}")))
        });
        let press = move |this: &mut Self,
                          _: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<Self>| {
            this.focus_handle.focus(window, cx);
            this.choose(at, cx);
        };
        h_flex()
            .id(("revision", at))
            .role(Role::Row)
            .aria_label(label)
            .aria_selected(is_chosen)
            .w_full()
            .h(ui(ROW))
            .px(ui(12.))
            .gap(ui(8.))
            .border_b_1()
            .border_color(colors.border)
            .when(is_chosen, |row| row.bg(colors.selected))
            .when(!is_chosen, |row| row.hover(|row| row.bg(colors.hover)))
            .on_mouse_down(MouseButton::Left, cx.listener(press))
            .on_mouse_down(MouseButton::Right, cx.listener(press))
            .child(avatar(&commit.author, &commit.email, 20., cx))
            .child(div().min_w_0().truncate().child(commit.subject.clone()))
            .child(div().flex_1().min_w_0().truncate().text_color(colors.secondary).children(note))
            .children(counts)
            .child(
                div()
                    .flex_none()
                    .font_family(mono)
                    .text_color(colors.secondary)
                    .child(commit.short_hash().to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .w(ui(64.))
                    .text_right()
                    .text_color(colors.secondary)
                    .child(ago(commit.time, now)),
            )
            .test_support()
            .into_any_element()
    }

    pub(super) fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = match self.listed() {
            None => return self.waiting(empty("Lendo o histórico...", cx)),
            Some([]) => return self.waiting(notice("Nenhum commit tem este arquivo ainda.", cx)),
            Some(revisions) => revisions.len(),
        };
        let this = cx.weak_entity();
        let list = uniform_list(
            "revisions",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let now = Timestamp::now();
                range.map(|at| this.render_revision(at, now, cx)).collect::<Vec<_>>()
            }),
        );
        div()
            .id("file-history")
            .role(Role::Table)
            .aria_label("Commits que mudaram o arquivo")
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .on_key_down(cx.listener(Self::on_history_key))
            .child(list.track_scroll(&self.history_scroll).size_full())
            .vertical_scrollbar(&self.history_scroll)
            .context_menu(move |menu, _, cx| menu::of_revision(menu, &this, cx))
            .into_any_element()
    }
}
