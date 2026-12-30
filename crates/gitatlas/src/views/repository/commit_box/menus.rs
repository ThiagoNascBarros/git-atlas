//! What helps to write a message: the types of Conventional Commits, who helped and the templates.

use gitatlas_core::{
    config::Template,
    vcs::git::{Conventional, Message, TYPES, split_type, with_breaking, with_type, without_type},
};
use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, WeakEntity,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::Button,
        h_flex,
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div, px,
};

use super::{CommitBox, CommitEvent};
use crate::{
    assets::AppIcon,
    theme::{colors, ui, ui_px},
    views::repository::side::tools_button,
};

/// More than this do not fit in the menu.
const MOST_PEOPLE: usize = 15;

/// How wide the menu of the types is.
const MENU: f32 = 580.;

/// What each one of [`TYPES`] is called, what it is for and a title with it.
fn meaning(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "feat" => ("Novidade", "Algo novo para quem usa o app", "busca commits pelo autor"),
        "fix" => ("Correção", "Conserta um erro", "mantém a aba quando a pasta some"),
        "docs" => {
            ("Documentação", "Muda textos e guias, sem mexer no código", "explica como instalar")
        }
        "style" => ("Formatação", "Espaços e estilo do código, e nada mais", "ordena os imports"),
        "refactor" => {
            ("Reorganização", "Muda o código por dentro, sem mudar o app", "separa o grafo")
        }
        "perf" => ("Desempenho", "Deixa mais rápido ou mais leve", "lê o histórico em partes"),
        "test" => ("Testes", "Cria ou ajusta testes, sem mudar o app", "cobre a troca de abas"),
        "build" => ("Compilação", "Dependências, pacote e compilação", "atualiza o GPUI"),
        "ci" => (
            "Integração contínua",
            "Verificações automáticas do servidor",
            "roda os testes em cada PR",
        ),
        "revert" => ("Reversão", "Desfaz um commit anterior", "busca commits pelo autor"),
        _ => ("Manutenção", "Tarefas que não cabem nos outros tipos", "prepara a versão 0.4.0"),
    }
}

fn item(
    label: impl Into<SharedString>,
    this: &WeakEntity<CommitBox>,
    act: impl Fn(&mut CommitBox, &mut Context<CommitBox>) + 'static,
) -> PopupMenuItem {
    listen(PopupMenuItem::new(label), this, act)
}

fn listen(
    item: PopupMenuItem,
    this: &WeakEntity<CommitBox>,
    act: impl Fn(&mut CommitBox, &mut Context<CommitBox>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    item.on_click(move |_, _, cx| {
        this.update(cx, |this, cx| act(this, cx)).ok();
    })
}

fn about_types(cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    v_flex()
        .py(ui(6.))
        .child(div().text_color(colors.text).font_semibold().child("Tipo do commit"))
        .child(div().text_size(ui(12.)).text_color(colors.secondary).child(
            "Segue o Conventional Commits: o tipo vai na frente do título e diz que mudança é esta.",
        ))
}

fn about_type(kind: &'static str, cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let (name, about, example) = meaning(kind);
    let mono = cx.theme().mono_font_family.clone();
    let accent = colors.accent;
    h_flex()
        // Inside the margins of the menu, and with room for the mark of the chosen one.
        .w(ui(MENU - 48.))
        .py(ui(4.))
        .gap(ui(12.))
        .child(
            div()
                .flex_none()
                .w(ui(68.))
                .font_family(mono)
                .font_semibold()
                .text_color(accent)
                .child(kind),
        )
        .child(
            v_flex().flex_1().min_w_0().child(div().font_semibold().child(name)).child(
                div()
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .truncate()
                    .child(format!("{about}. Ex.: {kind}: {example}")),
            ),
        )
}

impl CommitBox {
    /// The type in front of the title, and all the others with what each one means.
    pub(super) fn render_types(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self.message(cx).title;
        let current = Conventional::parse(&title);
        let kind = current.map(|it| it.kind.to_ascii_lowercase());
        let is_breaking = current.is_some_and(|it| it.is_breaking);
        // With the scope, that is not in the field either.
        let (shown, _) = split_type(&title);
        let shown = kind.is_some().then(|| shown.trim_end_matches(": ").to_owned());
        let name = match &shown {
            Some(shown) => format!("Tipo do commit: {shown}"),
            None => "Tipo do commit".to_owned(),
        };
        let shown = shown.unwrap_or_else(|| "Tipo".to_owned());
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let this = cx.weak_entity();
        Button::new("commit-type")
            .outline()
            .flex_none()
            .w(ui(92.))
            .h(ui(28.))
            .px(ui(8.))
            .accessibility_label(name)
            .tooltip("Tipo do commit (Conventional Commits)")
            .child(
                h_flex()
                    .w_full()
                    .gap(ui(4.))
                    .text_size(ui(12.))
                    .font_family(mono)
                    .child(div().flex_1().min_w_0().truncate().child(shown))
                    .child(
                        Icon::new(AppIcon::ChevronDown).size(ui(12.)).text_color(colors.secondary),
                    ),
            )
            .dropdown_menu(move |menu, window, cx| {
                let width = ui_px(MENU, cx);
                let menu = menu
                    .min_w(width)
                    .max_w(width)
                    .max_h(window.viewport_size().height - px(16.))
                    .scrollable(true)
                    .item(PopupMenuItem::element(|_, cx| about_types(cx)).disabled(true))
                    .separator();
                let menu = TYPES.into_iter().fold(menu, |menu, it| {
                    let row = PopupMenuItem::element(move |_, cx| about_type(it, cx))
                        .accessibility_label(format!("{it}: {}", meaning(it).0))
                        .checked(kind.as_deref() == Some(it));
                    menu.item(listen(row, &this, move |this, cx| {
                        this.change_title(|title| with_type(title, it), cx);
                    }))
                });
                let breaking = item("Quebra o que já existe (!)", &this, move |this, cx| {
                    this.change_title(|title| with_breaking(title, !is_breaking), cx);
                });
                let none = item("Sem tipo", &this, |this, cx| {
                    this.change_title(|title| without_type(title).to_owned(), cx);
                });
                menu.separator()
                    .item(breaking.checked(is_breaking).disabled(kind.is_none()))
                    .item(none.disabled(kind.is_none()))
            })
    }

    pub(super) fn render_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_new = |person: &&_| !self.coauthors.contains(person);
        let people: Vec<_> = self.people.iter().filter(is_new).take(MOST_PEOPLE).cloned().collect();
        let of_git = self.git_template.clone();
        let templates = self.templates.items.clone();
        let this = cx.weak_entity();
        let amend = self.amend;
        let can_amend = self.status.has_commits && !self.is_committing && !self.is_halfway();
        tools_button("commit-tools", "Ferramentas do commit", cx).dropdown_menu(
            move |menu, window, cx| {
                let icon = |icon: AppIcon| Some(Icon::new(icon));
                let menu = menu.min_w(ui_px(300., cx));
                let menu = if people.is_empty() {
                    let nobody = PopupMenuItem::new("Adicionar coautor").icon(AppIcon::Person);
                    menu.item(nobody.disabled(true))
                } else {
                    let (this, people) = (this.clone(), people.clone());
                    let label = "Adicionar coautor";
                    menu.submenu_with_icon(icon(AppIcon::Person), label, window, cx, {
                        move |menu, _, _| {
                            people.iter().fold(menu, |menu, person| {
                                let (name, person) = (person.name.clone(), person.clone());
                                menu.item(item(name, &this, move |this, cx| {
                                    this.coauthors.push(person.clone());
                                    cx.notify();
                                }))
                            })
                        }
                    })
                };
                let label = "Usar um modelo de mensagem";
                let menu = if of_git.is_none() && templates.is_empty() {
                    menu.item(PopupMenuItem::new(label).icon(AppIcon::Document).disabled(true))
                } else {
                    let (this, of_git, templates) =
                        (this.clone(), of_git.clone(), templates.clone());
                    menu.submenu_with_icon(icon(AppIcon::Document), label, window, cx, {
                        move |menu, _, _| {
                            let of_git = of_git.iter().map(|it| ("Do Git (commit.template)", it));
                            let own = templates.iter();
                            let own = own.map(|it: &Template| (it.name.as_str(), &it.message));
                            of_git.chain(own).fold(menu, |menu, (name, message)| {
                                let message = message.clone();
                                menu.item(item(name.to_owned(), &this, move |this, cx| {
                                    this.apply(&message, cx);
                                }))
                            })
                        }
                    })
                };
                let templates = item("Guardar e organizar modelos", &this, |_, cx| {
                    cx.emit(CommitEvent::Templates);
                });
                let correct = item("Corrigir o último commit", &this, move |this, cx| {
                    this.set_amend(!amend, cx);
                });
                menu.item(templates.icon(AppIcon::Save))
                    .separator()
                    .item(correct.icon(AppIcon::Edit).checked(amend).disabled(!can_amend))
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
