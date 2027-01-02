//! What the selected submodule is: where it comes from, and how far it is from what the project
//! uses.

use gitatlas_core::vcs::git::{Commit, Distance, Submodule};
use gpui_kit::{
    AnyElement, App, Context, Div, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::menu::Request;
use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::widgets::empty,
};

/// Something asked with the buttons.
pub struct SubmoduleEvent(pub Request);

#[derive(Default)]
pub struct SubmoduleView {
    submodule: Option<Submodule>,
    distance: Distance,
    is_read_only: bool,
}

impl EventEmitter<SubmoduleEvent> for SubmoduleView {}

impl SubmoduleView {
    pub fn set(
        &mut self,
        submodule: Option<Submodule>,
        distance: Distance,
        cx: &mut Context<Self>,
    ) {
        if (&submodule, &distance) != (&self.submodule, &self.distance) {
            (self.submodule, self.distance) = (submodule, distance);
            cx.notify();
        }
    }

    pub fn submodule(&self) -> Option<&Submodule> {
        self.submodule.as_ref()
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    fn button(label: &'static str, request: Request, cx: &mut Context<Self>) -> Button {
        Button::new(label)
            .label(label)
            .accessibility_label(label)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SubmoduleEvent(request.clone()))))
    }

    /// The first one is what most people want: to keep what is new here or, without anything new,
    /// to go where the project is.
    fn render_buttons(&self, submodule: &Submodule, cx: &mut Context<Self>) -> Option<Div> {
        let path = submodule.path.clone();
        let open = Self::button("Abrir em nova aba", Request::OpenSubmodule(path.clone()), cx);
        let update = Request::UpdateSubmodules(vec![path.clone()]);
        let is_ahead = submodule.apart.is_some_and(|(ahead, _)| ahead > 0);
        let can_use = submodule.is_conflicted || is_ahead;
        let choose = Self::button("Usar o commit da pasta", Request::UseSubmodule(path), cx);
        let mut buttons = match (&submodule.folder, submodule.is_same()) {
            (None, _) => vec![Self::button("Iniciar e baixar", update, cx).primary()],
            (_, true) => vec![open],
            _ if submodule.is_conflicted => vec![choose.primary(), open],
            _ if can_use => {
                vec![choose.primary(), Self::button("Voltar ao do projeto", update, cx), open]
            }
            _ => vec![Self::button("Atualizar para o do projeto", update, cx).primary(), open],
        };
        if self.is_read_only {
            buttons.retain(|_| submodule.is_same());
        }
        let first = (!buttons.is_empty()).then(|| buttons.remove(0))?;
        let others = buttons.into_iter().map(|button| button.flex_1());
        let others: Vec<_> = others.collect();
        let buttons = v_flex().flex_none().p(ui(12.)).gap(ui(8.));
        let buttons = buttons.border_t_1().border_color(colors(cx).border);
        Some(
            buttons
                .child(first.w_full())
                .when(!others.is_empty(), |it| it.child(h_flex().gap(ui(8.)).children(others))),
        )
    }
}

/// How it is, in a few words, and whether someone should look at it.
fn situation(submodule: &Submodule) -> (AppIcon, String, bool) {
    let commits = |number: usize| count(number, "commit", "commits");
    let moved = |text| (AppIcon::ArrowSwap, text, true);
    match submodule.apart {
        _ if submodule.is_conflicted => {
            let text = "Os dois lados escolheram commits diferentes";
            (AppIcon::Warning, text.into(), true)
        }
        _ if submodule.folder.is_none() => {
            (AppIcon::Info, "Ainda não foi baixado neste computador".into(), false)
        }
        _ if submodule.is_same() => {
            (AppIcon::Checkmark, "No commit que o projeto usa".into(), false)
        }
        None => moved("A pasta ainda não tem o commit que o projeto usa".into()),
        Some((ahead, 0)) => moved(format!("{} à frente do que o projeto usa", commits(ahead))),
        Some((0, behind)) => moved(format!("{} atrás do que o projeto usa", commits(behind))),
        Some((ahead, behind)) => {
            moved(format!("{} à frente e {behind} atrás do que o projeto usa", commits(ahead)))
        }
    }
}

fn line(name: &'static str, hash: &str, cx: &App) -> Div {
    let short = hash.get(..7).unwrap_or(hash).to_owned();
    h_flex()
        .h(ui(32.))
        .px(ui(12.))
        .gap(ui(8.))
        .child(div().flex_none().w(ui(96.)).text_color(colors(cx).secondary).child(name))
        .child(div().font_family(cx.theme().mono_font_family.clone()).child(short))
}

fn commits(name: &'static str, total: usize, commits: &[Commit], cx: &App) -> Option<AnyElement> {
    let secondary = colors(cx).secondary;
    let rows = commits.iter().map(|commit| {
        h_flex()
            .id(SharedString::from(commit.hash.clone()))
            .role(Role::ListItem)
            .aria_label(commit.subject.clone())
            .h(ui(28.))
            .gap(ui(8.))
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(secondary)
                    .child(commit.short_hash().to_owned()),
            )
            .child(div().min_w_0().truncate().child(commit.subject.clone()))
            .test_support()
    });
    let hidden = total.saturating_sub(commits.len());
    let title = h_flex()
        .id(name)
        .role(Role::Heading)
        .aria_label(format!("{name}, {total}"))
        .h(ui(28.))
        .text_size(ui(12.))
        .font_semibold()
        .text_color(secondary)
        .child(div().flex_1().child(name))
        .child(total.to_string())
        .test_support();
    let more = format!("e mais {}", count(hidden, "commit", "commits"));
    let list = v_flex()
        .child(title)
        .children(rows)
        .when(hidden > 0, |list| list.child(div().h(ui(28.)).text_color(secondary).child(more)));
    (!commits.is_empty()).then(|| list.into_any_element())
}

impl Render for SubmoduleView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(submodule) = self.submodule.clone() else {
            return empty("Escolha um submódulo no painel da esquerda.", cx).into_any_element();
        };
        let mono = cx.theme().mono_font_family.clone();
        let palette = colors(cx);
        let path = submodule.path.display().to_string();
        let (icon, text, is_warning) = situation(&submodule);
        let situation = h_flex()
            .id("submodule-situation")
            .role(Role::Status)
            .aria_label(text.clone())
            .items_start()
            .gap(ui(8.))
            .when(is_warning, |it| it.font_semibold().text_color(palette.warning))
            .child(div().flex_none().pt(ui(2.)).child(Icon::new(icon).size(ui(16.))))
            .child(div().flex_1().min_w_0().child(text))
            .test_support();
        let project =
            (!submodule.is_conflicted).then(|| line("O projeto usa", &submodule.project, cx));
        let folder = submodule.folder.as_ref().map(|hash| line("Na pasta", hash, cx));
        let hashes = v_flex()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .children(project)
            .when_some(folder, |it, folder| {
                it.child(folder.when(!submodule.is_conflicted, |it| {
                    it.border_t_1().border_color(palette.border)
                }))
            });
        let changed = (submodule.changed > 0).then(|| {
            let text = count(submodule.changed, "arquivo alterado", "arquivos alterados");
            div()
                .text_color(palette.secondary)
                .child(format!("{text} na pasta, que nenhum commit tem ainda."))
        });
        let (ahead, behind) =
            submodule.apart.filter(|_| !submodule.is_conflicted).unwrap_or_default();
        let more = commits("Commits a mais", ahead, &self.distance.more, cx).filter(|_| ahead > 0);
        let fewer = commits("Commits a menos", behind, &self.distance.fewer, cx);
        let about = v_flex()
            .id("submodule-about")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(ui(12.))
            .gap(ui(12.))
            .child(
                div()
                    .id("submodule-path")
                    .role(Role::Heading)
                    .aria_label(path.clone())
                    .text_size(ui(15.))
                    .font_semibold()
                    .child(path)
                    .test_support(),
            )
            .children(
                submodule
                    .url
                    .clone()
                    .map(|url| div().font_family(mono).text_color(palette.secondary).child(url)),
            )
            .child(situation)
            .child(hashes)
            .children(changed)
            .children(more)
            .children(fewer.filter(|_| behind > 0));
        let buttons = self.render_buttons(&submodule, cx);
        v_flex().size_full().child(about).children(buttons).into_any_element()
    }
}
