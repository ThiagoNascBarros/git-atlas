//! What the selected commit is: its message, who made it, where it came from and its files.

use gitatlas_core::vcs::git::{Commit, CommitDetails, Message, Person, Signature, Trailers};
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
    px, relative,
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
        widgets::{empty, toast},
    },
};

/// More people than this only have their number.
const MOST_FACES: usize = 2;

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
    /// The details that few people need. It stays as it was from one commit to the next.
    shows_more: bool,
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
            shows_more: false,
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

    pub fn copy_hash(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Who made it and, one over the other, who helped.
    fn render_authors(
        &self,
        details: &CommitDetails,
        coauthors: &[Person],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let commit = &details.commit;
        let others: Vec<_> = coauthors.iter().filter(|it| it.email != commit.email).collect();
        let faces = others.iter().take(MOST_FACES).map(|person| {
            div().ml(ui(-10.)).rounded_full().border_2().border_color(colors.panel).child(avatar(
                &person.name,
                &person.email,
                24.,
                cx,
            ))
        });
        let with = match others.as_slice() {
            [] => None,
            [one] => Some(one.name.clone()),
            [one, other] => Some(format!("{} e {}", one.name, other.name)),
            [one, rest @ ..] => Some(format!("{} e mais {}", one.name, rest.len())),
        };
        let names = match &with {
            Some(with) => format!("{} com {with}", commit.author),
            None => commit.author.clone(),
        };
        h_flex()
            .gap(ui(8.))
            .child(
                h_flex()
                    .flex_none()
                    .child(avatar(&commit.author, &commit.email, 24., cx))
                    .children(faces),
            )
            .child(
                h_flex()
                    .id("commit-authors")
                    .aria_label(names)
                    .flex_1()
                    .min_w_0()
                    .gap(ui(4.))
                    .child(div().truncate().font_semibold().child(commit.author.clone()))
                    .when_some(with, |row, with| {
                        row.child(div().flex_none().text_color(colors.secondary).child("com"))
                            .child(div().truncate().font_semibold().child(with))
                    })
                    .test_support(),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(colors.secondary)
                    .child(ago(commit.time, Timestamp::now())),
            )
    }

    /// In a box as the one it was written in, to tell it from the rest, but with nothing to type.
    fn render_message(
        &self,
        details: &CommitDetails,
        message: &Message,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let name = if details.is_stash { "Mensagem do stash" } else { "Mensagem do commit" };
        let body = (!message.body.is_empty()).then(|| message.body.clone());
        v_flex().gap(ui(4.)).child(div().text_size(ui(12.)).font_semibold().child(name)).child(
            v_flex()
                .id("commit-message")
                .role(Role::Group)
                .aria_label(name)
                .px(ui(12.))
                .py(ui(10.))
                .gap(ui(8.))
                .max_h(ui(200.))
                .overflow_y_scroll()
                .rounded(px(6.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.window)
                .child(
                    div()
                        .id("commit-subject")
                        .role(Role::Heading)
                        .aria_label(details.commit.subject.clone())
                        .font_semibold()
                        .child(details.commit.subject.clone())
                        .test_support(),
                )
                .children(body.map(|body| div().text_color(colors.secondary).child(body)))
                .test_support(),
        )
    }

    fn render_more(
        &self,
        details: &CommitDetails,
        others: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let commit = &details.commit;
        let when = commit.time.to_zoned(TimeZone::system()).strftime("%d/%m/%Y, %H:%M").to_string();
        // Someone else may have put it where it is, as in a rebase or a merge on the server.
        let committer = (details.committer != commit.author)
            .then(|| field("Gravado por", details.committer.clone(), cx));
        let mono = cx.theme().mono_font_family.clone();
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
            .text_size(ui(12.))
            .gap(ui(2.))
            .child(field("E-mail", commit.email.clone(), cx))
            .child(field("Data", when, cx))
            .children(committer)
            .when(!parents.is_empty(), |list| {
                let name = if parents.len() == 1 { "Pai" } else { "Pais" };
                let parents = h_flex().gap(ui(10.)).font_family(mono).children(parents);
                list.child(row(name, parents, cx))
            })
            .children(others.into_iter().map(|(name, value)| field(name, value, cx)))
    }

    fn render_about(
        &self,
        details: &CommitDetails,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (message, Trailers { coauthors, others }) =
            Message::parse(&details.message).split_trailers();
        let shows_more = self.shows_more;
        let arrow = if shows_more { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        let more = "Mais detalhes";
        v_flex()
            .p(ui(12.))
            .gap(ui(12.))
            .child(self.render_authors(details, &coauthors, cx))
            .children(self.signature.as_ref().map(|signature| seal(signature, cx)))
            .child(self.render_message(details, &message, cx))
            .children(self.render_lost(&details.commit, cx))
            .children(self.render_tested(&details.commit, cx))
            .children(self.render_stash_actions(details, cx))
            .child(
                h_flex().child(
                    Button::new("commit-more")
                        .ghost()
                        .h(ui(24.))
                        .px(ui(6.))
                        .ml(ui(-6.))
                        .accessibility_label(more)
                        .child(
                            h_flex().gap(ui(6.)).child(Icon::new(arrow).size(ui(12.))).child(more),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shows_more = !this.shows_more;
                            cx.notify();
                        })),
                ),
            )
            .when(shows_more, |it| it.child(self.render_more(details, others, cx)))
    }
}

fn row(
    name: impl Into<SharedString>,
    value: impl IntoElement,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    h_flex()
        .items_start()
        .min_h(ui(22.))
        .gap(ui(8.))
        .child(
            div()
                .flex_none()
                .w(ui(96.))
                .truncate()
                .text_color(colors(cx).secondary)
                .child(name.into()),
        )
        .child(div().flex_1().min_w_0().child(value))
}

fn field(
    name: impl Into<SharedString>,
    value: impl Into<SharedString>,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    row(name, value.into(), cx)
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
