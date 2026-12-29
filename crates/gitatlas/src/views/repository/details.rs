//! What the selected commit is: its message, who made it, where it came from and its files.

use gitatlas_core::vcs::git::{Commit, CommitDetails, Signature};
use gpui_kit::{
    AnyElement, AppContext as _, ClipboardItem, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        notification::NotificationType,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    relative,
};
use jiff::{Timestamp, tz::TimeZone};

use super::{
    StashAction,
    files::{FilesView, Section, SectionKind},
    menu::{Origin, Request},
    seal::seal,
};
use crate::{
    assets::AppIcon,
    text::ago,
    theme::{colors, ui},
    views::{
        avatar::avatar,
        widgets::{empty, icon_button, toast},
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailsEvent {
    /// Go to another commit, by its hash.
    GoTo(String),
    /// Do this with the stash on screen, by its hash.
    Stash(StashAction, String),
    Ask(Request),
}

pub struct DetailsView {
    details: Option<CommitDetails>,
    /// Checking takes longer, so it comes later.
    signature: Option<Signature>,
    /// The hash of a commit that no branch has.
    lost: Option<String>,
    /// The hash of the one that is checked out for someone to test.
    tested: Option<String>,
    files: Entity<FilesView>,
    is_read_only: bool,
}

impl EventEmitter<DetailsEvent> for DetailsView {}

impl DetailsView {
    pub fn new(as_tree: bool, cx: &mut Context<Self>) -> Self {
        Self {
            details: None,
            signature: None,
            lost: None,
            tested: None,
            files: cx.new(|cx| FilesView::new(as_tree, cx)),
            is_read_only: false,
        }
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn details(&self) -> Option<&CommitDetails> {
        self.details.as_ref()
    }

    pub fn files(&self) -> &Entity<FilesView> {
        &self.files
    }

    pub fn set(&mut self, details: Option<CommitDetails>, cx: &mut Context<Self>) {
        let files = details
            .as_ref()
            .map(|details| Section { kind: SectionKind::Commit, files: details.files.clone() });
        self.files.update(cx, |it, cx| {
            it.unselect(cx);
            it.set(files.into_iter().collect(), cx);
        });
        let hash = |details: &CommitDetails| details.commit.hash.clone();
        if self.details.as_ref().map(hash) != details.as_ref().map(hash) {
            self.signature = None;
        }
        self.details = details;
        cx.notify();
    }

    /// The one of the commit on screen.
    pub fn set_signature(&mut self, signature: Option<Signature>, cx: &mut Context<Self>) {
        self.signature = signature;
        cx.notify();
    }

    /// The commit with this hash is one that no branch has, if it is the one on screen.
    pub fn set_lost(&mut self, lost: Option<String>, cx: &mut Context<Self>) {
        self.lost = lost;
        cx.notify();
    }

    pub fn set_tested(&mut self, tested: Option<String>, cx: &mut Context<Self>) {
        self.tested = tested;
        cx.notify();
    }

    fn render_tested(&self, commit: &Commit, cx: &mut Context<Self>) -> Option<AnyElement> {
        const TESTED: &str = "Os arquivos estão como neste commit. Teste e diga se o erro aparece.";
        self.tested.as_ref().filter(|hash| **hash == commit.hash)?;
        let note = div().id("tested-commit").aria_label(TESTED);
        let note = note.text_color(colors(cx).secondary).child(TESTED).test_support();
        Some(note.into_any_element())
    }

    fn render_lost(&self, commit: &Commit, cx: &mut Context<Self>) -> Option<AnyElement> {
        const LOST: &str =
            "Nenhuma branch tem este commit. O Git o apaga depois de algumas semanas.";
        self.lost.as_ref().filter(|hash| **hash == commit.hash)?;
        let from = Origin {
            revision: commit.hash.clone(),
            name: format!("commit {}", commit.short_hash()),
        };
        let button = Button::new("branch-from-lost")
            .primary()
            .small()
            .w_full()
            .icon(Icon::new(AppIcon::Branch).size(ui(14.)))
            .label("Criar branch daqui")
            .accessibility_label("Criar branch daqui")
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(DetailsEvent::Ask(Request::CreateBranch(Some(from.clone()))));
            }));
        let warning = Icon::new(AppIcon::Warning).flex_none().size(ui(16.));
        let notice = v_flex()
            .gap(ui(8.))
            .child(
                h_flex()
                    .id("lost-commit")
                    .aria_label(LOST)
                    .items_start()
                    .gap(ui(6.))
                    .child(warning.text_color(colors(cx).warning))
                    .child(div().flex_1().min_w_0().child(LOST))
                    .test_support(),
            )
            .when(!self.is_read_only, |notice| notice.child(button));
        Some(notice.into_any_element())
    }

    fn copy_hash(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(details) = &self.details {
            cx.write_to_clipboard(ClipboardItem::new_string(details.commit.hash.clone()));
            window.push_notification(toast(NotificationType::Success, "Hash copiado"), cx);
        }
    }

    fn render_stash_actions(
        &self,
        details: &CommitDetails,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let buttons = StashAction::ALL.map(|action| {
            let hash = details.commit.hash.clone();
            Button::new(action.name())
                .small()
                .when(action == StashAction::Apply, |button| button.primary())
                .label(action.name())
                .accessibility_label(action.name())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(DetailsEvent::Stash(action, hash.clone()));
                }))
        });
        (details.is_stash && !self.is_read_only)
            .then(|| h_flex().flex_wrap().gap(ui(6.)).children(buttons))
    }

    fn render_about(
        &self,
        details: &CommitDetails,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let secondary = colors(cx).secondary;
        let commit = &details.commit;
        let body = details.message.split_once('\n').map(|(_, body)| body.trim());
        let body = body
            .filter(|body| !body.is_empty())
            .map(|body| div().text_color(secondary).child(SharedString::from(body.to_owned())));
        let mono = cx.theme().mono_font_family.clone();
        let when = commit.time.to_zoned(TimeZone::system()).strftime("%d/%m/%Y, %H:%M").to_string();
        // Someone else may have put it where it is, as in a rebase or a merge on the server.
        let committer = (details.committer != commit.author)
            .then(|| field("Gravado por", details.committer.clone(), cx));
        let parents: Vec<_> = commit
            .parents
            .iter()
            .enumerate()
            .map(|(index, parent)| {
                let short = parent.get(..7).unwrap_or(parent).to_owned();
                let parent = parent.clone();
                Button::new(("parent", index))
                    .link()
                    .label(short.clone())
                    .accessibility_label(format!("Ir para o pai {short}"))
                    .tooltip("Ir para este commit")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(DetailsEvent::GoTo(parent.clone()));
                    }))
            })
            .collect();
        v_flex()
            .p(ui(12.))
            .gap(ui(12.))
            .child(
                div()
                    .id("commit-subject")
                    .role(Role::Heading)
                    .aria_label(commit.subject.clone())
                    .text_size(ui(15.))
                    .line_height(ui(20.))
                    .font_semibold()
                    .child(commit.subject.clone())
                    .test_support(),
            )
            .children(self.signature.as_ref().map(|signature| seal(signature, cx)))
            .children(body)
            .children(self.render_stash_actions(details, cx))
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(avatar(&commit.author, &commit.email, 24., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(commit.author.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(ui(12.))
                                    .text_color(secondary)
                                    .child(commit.email.clone()),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .items_end()
                            .text_color(secondary)
                            .child(ago(commit.time, Timestamp::now()))
                            .child(div().text_size(ui(12.)).child(when)),
                    ),
            )
            .child(
                v_flex()
                    .gap(ui(4.))
                    .children(committer)
                    .child(
                        field("Hash", "", cx)
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .child(commit.short_hash().to_owned()),
                            )
                            .child(
                                icon_button("copy-hash", AppIcon::Copy, "Copiar hash").on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.copy_hash(window, cx);
                                    }),
                                ),
                            ),
                    )
                    .when(!parents.is_empty(), |list| {
                        let name = if parents.len() == 1 { "Pai" } else { "Pais" };
                        list.child(
                            field(name, "", cx)
                                .child(h_flex().gap(ui(10.)).font_family(mono).children(parents)),
                        )
                    }),
            )
            .children(self.render_lost(commit, cx))
            .children(self.render_tested(commit, cx))
    }
}

fn field(name: &'static str, value: impl Into<SharedString>, cx: &gpui_kit::App) -> gpui_kit::Div {
    h_flex()
        .min_h(ui(24.))
        .gap(ui(8.))
        .child(div().flex_none().w(ui(80.)).text_color(colors(cx).secondary).child(name))
        .child(value.into())
}

impl Render for DetailsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(details) = &self.details else {
            return empty("Escolha um commit no histórico.", cx).into_any_element();
        };
        let border = colors(cx).border;
        v_flex()
            .size_full()
            .child(
                // A long message scrolls, so that the files are always in sight.
                div()
                    .id("commit-about")
                    .flex_none()
                    .max_h(relative(0.6))
                    .overflow_y_scroll()
                    .child(self.render_about(details, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pt(ui(6.))
                    .border_t_1()
                    .border_color(border)
                    .child(self.files.clone()),
            )
            .into_any_element()
    }
}
