//! What helps to write a message: the types of Conventional Commits and the templates.

use gitatlas_core::{
    config::Template,
    vcs::git::{Conventional, Message, TYPES, with_breaking, with_type},
};
use gpui_kit::{
    Context, IntoElement, Styled as _, WeakEntity,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
};

use super::{CommitBox, CommitEvent};
use crate::{assets::AppIcon, theme::ui};

/// What each one of [`TYPES`] is for.
fn meaning(kind: &str) -> &'static str {
    match kind {
        "feat" => "algo novo para quem usa",
        "fix" => "corrige um erro",
        "docs" => "só documentação",
        "style" => "só a formatação do código",
        "refactor" => "muda o código, não o que ele faz",
        "perf" => "fica mais rápido ou mais leve",
        "test" => "só testes",
        "build" => "compilação e dependências",
        "ci" => "integração contínua",
        "revert" => "desfaz outro commit",
        _ => "manutenção",
    }
}

pub(super) fn tool(id: &'static str, icon: AppIcon, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .size(ui(24.))
        .p_0()
        .icon(Icon::new(icon).size(ui(16.)))
        .accessibility_label(label)
        .tooltip(label)
}

fn item(
    label: impl Into<gpui_kit::SharedString>,
    this: &WeakEntity<CommitBox>,
    act: impl Fn(&mut CommitBox, &mut Context<CommitBox>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label).on_click(move |_, _, cx| {
        this.update(cx, |this, cx| act(this, cx)).ok();
    })
}

impl CommitBox {
    pub(super) fn render_types(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self.message(cx).title;
        let current = Conventional::parse(&title);
        let kind = current.map(|it| it.kind.to_ascii_lowercase());
        let is_breaking = current.is_some_and(|it| it.is_breaking);
        let this = cx.weak_entity();
        tool("commit-type", AppIcon::Tag, "Tipo do commit").dropdown_menu(move |menu, _, _| {
            let menu = TYPES.into_iter().fold(menu, |menu, it| {
                let item = item(format!("{it}: {}", meaning(it)), &this, move |this, cx| {
                    this.change_title(|title| with_type(title, it), cx);
                });
                menu.item(item.checked(kind.as_deref() == Some(it)))
            });
            let breaking = item("Quebra o que já existe (!)", &this, move |this, cx| {
                this.change_title(|title| with_breaking(title, !is_breaking), cx);
            });
            menu.separator().item(breaking.checked(is_breaking).disabled(kind.is_none()))
        })
    }

    pub(super) fn render_templates(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let of_git = self.git_template.clone();
        let templates = self.templates.items.clone();
        tool("commit-templates", AppIcon::Document, "Modelos de mensagem").dropdown_menu(
            move |menu, _, _| {
                let of_git = of_git.iter().map(|it| ("Do Git (commit.template)", it));
                let own = templates.iter().map(|it: &Template| (it.name.as_str(), &it.message));
                let mut all = of_git.chain(own).peekable();
                let has_any = all.peek().is_some();
                let menu = all.fold(menu, |menu, (name, message)| {
                    let message = message.clone();
                    menu.item(item(name.to_owned(), &this, move |this, cx| {
                        this.apply(&message, cx);
                    }))
                });
                let menu = if has_any { menu.separator() } else { menu };
                menu.item(item("Guardar e organizar modelos", &this, |_, cx| {
                    cx.emit(CommitEvent::Templates);
                }))
            },
        )
    }

    fn change_title(&mut self, change: impl FnOnce(&str) -> String, cx: &mut Context<Self>) {
        let Message { title, body } = self.message(cx);
        self.wants_focus = true;
        self.fill(Message { title: change(&title), body }, cx);
    }

    /// What the user wrote stays, and gets what it does not have.
    fn apply(&mut self, template: &Message, cx: &mut Context<Self>) {
        let mut message = template.clone();
        if self.is_untouched(cx) {
            self.applied = Some(message.clone());
        } else {
            let written = self.message(cx);
            if !written.title.is_empty() {
                message.title = written.title;
            }
            let body = message.body.trim();
            message.body = match written.body.contains(body) {
                true => written.body,
                false if written.body.is_empty() => body.to_owned(),
                false => format!("{}\n\n{body}", written.body),
            };
        }
        self.wants_focus = true;
        self.fill(message, cx);
    }
}
