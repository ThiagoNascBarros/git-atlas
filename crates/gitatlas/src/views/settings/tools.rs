//! Which programs solve conflicts and compare files.

use gitatlas_core::tools::{Configured, Purpose, ToolChoice, ToolSetting, Toolbox};
use gpui_kit::{
    AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        StyledExt as _, h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{SettingsEvent, SettingsView, group};
use crate::theme::{colors, ui};

/// The commands that the user writes.
pub(super) struct Commands {
    merge: Entity<InputState>,
    compare: Entity<InputState>,
}

impl Commands {
    fn of(&self, purpose: Purpose) -> &Entity<InputState> {
        match purpose {
            Purpose::Merge => &self.merge,
            Purpose::Compare => &self.compare,
        }
    }
}

fn title(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Merge => "Resolver conflitos",
        Purpose::Compare => "Comparar arquivos",
    }
}

/// What the choice does.
fn about(purpose: Purpose, choice: ToolChoice, tools: Option<&Toolbox>) -> String {
    let text = match (choice, purpose) {
        (ToolChoice::Git, _) => {
            return tools.map(|it| about_git(purpose, configured(purpose, it))).unwrap_or_default();
        }
        (ToolChoice::Olaria, _) => "Abre a pasta do repositório na Olaria",
        (ToolChoice::VsCode, Purpose::Merge) => "Abre no editor de três partes",
        (ToolChoice::Meld | ToolChoice::KDiff3, Purpose::Merge) => {
            "Abre as três versões lado a lado"
        }
        (ToolChoice::Custom, Purpose::Merge) => {
            "Um comando seu, com $LOCAL, $BASE, $REMOTE e $MERGED"
        }
        (ToolChoice::Custom, Purpose::Compare) => "Um comando seu, com $LOCAL e $REMOTE",
        (_, Purpose::Compare) => "Abre as duas versões lado a lado",
    };
    text.to_owned()
}

fn configured(purpose: Purpose, tools: &Toolbox) -> &Configured {
    match purpose {
        Purpose::Merge => &tools.git_merge,
        Purpose::Compare => &tools.git_compare,
    }
}

fn about_git(purpose: Purpose, configured: &Configured) -> String {
    match (&configured.setting, purpose) {
        (Some((name, _)), Purpose::Compare) if name.starts_with("merge.") => {
            "diff.tool não está definido; usa a mesma dos conflitos".to_owned()
        }
        (Some((name, value)), _) => format!("{name} está como {value}"),
        (None, Purpose::Merge) => {
            "merge.tool não está definido; usa a primeira instalada".to_owned()
        }
        (None, Purpose::Compare) => {
            "diff.tool não está definido; usa a primeira instalada".to_owned()
        }
    }
}

/// Whether it can be used, in a word or two.
fn state(purpose: Purpose, choice: ToolChoice, tools: &Toolbox) -> String {
    let is_installed = tools.installed.contains(&choice);
    match choice {
        ToolChoice::Custom => String::new(),
        ToolChoice::Git => {
            let configured = configured(purpose, tools);
            match &configured.tool {
                Some(tool) => tool.name().to_owned(),
                None if configured.needs_terminal() => "só abre no terminal".to_owned(),
                None if configured.setting.is_some() => "não instalada".to_owned(),
                None => "nenhuma instalada".to_owned(),
            }
        }
        ToolChoice::Olaria if is_installed => "instalada".to_owned(),
        ToolChoice::Olaria => "não instalada".to_owned(),
        _ if is_installed => "instalado".to_owned(),
        _ => "não instalado".to_owned(),
    }
}

impl SettingsView {
    pub fn set_tools(&mut self, tools: Toolbox, cx: &mut Context<Self>) {
        self.tools = Some(tools);
        cx.notify();
    }

    fn setting(&self, purpose: Purpose) -> &ToolSetting {
        match purpose {
            Purpose::Merge => &self.settings.tools.merge,
            Purpose::Compare => &self.settings.tools.compare,
        }
    }

    pub(super) fn render_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.commands.get_or_insert_with(|| {
            let mut field = |purpose: Purpose, example: &'static str| {
                let command = match purpose {
                    Purpose::Merge => &self.settings.tools.merge.command,
                    Purpose::Compare => &self.settings.tools.compare.command,
                };
                let input = cx.new(|cx| {
                    InputState::new(window, cx).placeholder(example).default_value(command.clone())
                });
                cx.subscribe(&input, move |this: &mut Self, input, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        let command = input.read(cx).value().to_string();
                        let choice = this.setting(purpose).choice;
                        cx.emit(SettingsEvent::Tool(purpose, ToolSetting { choice, command }));
                    }
                })
                .detach();
                input
            };
            let merge = r#"meld "$LOCAL" "$BASE" "$REMOTE" -o "$MERGED""#;
            Commands {
                merge: field(Purpose::Merge, merge),
                compare: field(Purpose::Compare, r#"meld "$LOCAL" "$REMOTE""#),
            }
        });
        let groups = [Purpose::Merge, Purpose::Compare].map(|it| self.render_purpose(it, cx));
        v_flex().gap(ui(20.)).children(groups)
    }

    fn render_purpose(&self, purpose: Purpose, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choices = purpose.choices();
        let last = choices.len() - 1;
        let rows: Vec<_> = choices
            .iter()
            .enumerate()
            .map(|(at, choice)| self.render_choice(purpose, *choice, at == last, cx))
            .collect();
        group(cx)
            .id(title(purpose))
            .role(Role::RadioGroup)
            .aria_label(title(purpose))
            .child(
                div()
                    .px(ui(16.))
                    .py(ui(12.))
                    .border_b_1()
                    .border_color(colors(cx).border)
                    .font_semibold()
                    .child(title(purpose)),
            )
            .children(rows)
    }

    fn render_choice(
        &self,
        purpose: Purpose,
        choice: ToolChoice,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let setting = self.setting(purpose);
        let is_chosen = setting.choice == choice;
        let tools = self.tools.as_ref();
        let is_missing = !matches!(choice, ToolChoice::Git | ToolChoice::Custom)
            && tools.is_some_and(|it| !it.installed.contains(&choice));
        let picked = ToolSetting { choice, command: setting.command.clone() };
        let state = tools.map(|it| state(purpose, choice, it)).unwrap_or_default();
        let name = format!("{}: {}", title(purpose), choice.name());
        let about = about(purpose, choice, tools);
        let field = (choice == ToolChoice::Custom && is_chosen)
            .then_some(self.commands.as_ref())
            .flatten()
            .map(|commands| {
                let id = match purpose {
                    Purpose::Merge => "merge-command",
                    Purpose::Compare => "compare-command",
                };
                let label = format!("Comando para {}", title(purpose).to_lowercase());
                Input::new(commands.of(purpose)).id(id).aria_label(label).bg(colors.editor)
            });
        let dot = div()
            .flex_none()
            .size(ui(16.))
            .rounded_full()
            .border_1()
            .border_color(if is_chosen { colors.accent } else { colors.control })
            .flex()
            .items_center()
            .justify_center()
            .when(is_chosen, |dot| dot.child(div().size(ui(8.)).rounded_full().bg(colors.accent)));
        let row = h_flex()
            .id(SharedString::from(name.clone()))
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_description(format!("{about}. {state}"))
            .aria_selected(is_chosen)
            .min_h(ui(56.))
            .px(ui(16.))
            .py(ui(8.))
            .gap(ui(12.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .map(|row| match is_missing {
                true => row.text_color(colors.faint),
                false => row
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|row| row.bg(colors.hover))
                    .focus_visible(|row| row.border_color(colors.focus))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(SettingsEvent::Tool(purpose, picked.clone()));
                    })),
            })
            .child(dot)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_semibold().child(choice.name()))
                    .child(
                        div()
                            .id("about")
                            .aria_label(about.clone())
                            .when(!is_missing, |it| it.text_color(colors.secondary))
                            .child(about)
                            .test_support(),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .when(!is_missing, |it| it.text_color(colors.secondary))
                    .child(state),
            )
            .test_support();
        v_flex()
            .when(!is_last, |it| it.border_b_1().border_color(colors.border))
            .child(row)
            .children(field.map(|field| div().pl(ui(45.)).pr(ui(16.)).pb(ui(14.)).child(field)))
            .rounded_b(px(if is_last { 8. } else { 0. }))
    }
}
