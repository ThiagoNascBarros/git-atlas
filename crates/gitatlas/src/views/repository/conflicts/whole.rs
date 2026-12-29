//! A file with nothing to join line by line: the choice is of the whole of it.

use gitatlas_core::vcs::git::MergeSide;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{Disableable as _, Icon, StyledExt as _, button::Button, h_flex, v_flex},
    div,
};

use super::{Body, ConflictsEvent, ConflictsView};
use crate::{
    assets::AppIcon,
    text::size,
    theme::{colors, ui},
    views::{repository::files::file_name, widgets::card},
};

impl ConflictsView {
    pub(super) fn render_whole(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = &self.open else { return div().into_any_element() };
        let (path, names) = (&open.file.path, &open.file.names);
        let name = file_name(path);
        let take = |side| ConflictsEvent::TakeSide(path.clone(), side);
        let delete = ConflictsEvent::Delete(path.clone());
        let of_size = |bytes: Option<u64>| bytes.map(size).unwrap_or_default();
        let (title, text, choices) = match open.body {
            Body::Text(_) => return div().into_any_element(),
            Body::Missing(side) => {
                let (gone, changed, other) = match side {
                    MergeSide::Current => (&names.current, &names.incoming, MergeSide::Incoming),
                    MergeSide::Incoming => (&names.incoming, &names.current, MergeSide::Current),
                };
                (
                    format!("{name} foi apagado em um lado"),
                    format!("{gone} apagou o arquivo, e {changed} mudou o conteúdo dele."),
                    vec![
                        ("Ficar com o arquivo", format!("Como está em {changed}"), take(other)),
                        ("Apagar o arquivo", format!("Como fez {gone}"), delete),
                    ],
                )
            }
            Body::Gone => (
                format!("{name} não existe mais"),
                "Os dois lados apagaram ou mudaram o nome deste arquivo.".to_owned(),
                vec![("Apagar o arquivo", "Como fizeram os dois lados".to_owned(), delete)],
            ),
            Body::NotText { current, incoming } => {
                let about = |name: &str, bytes| format!("{name} · {}", of_size(bytes));
                (
                    format!("{name} não pode ser juntado por linhas"),
                    "É um arquivo binário, e só uma das versões pode ficar.".to_owned(),
                    vec![
                        (
                            "Versão de Atual",
                            about(&names.current, current),
                            take(MergeSide::Current),
                        ),
                        (
                            "Versão de Entrada",
                            about(&names.incoming, incoming),
                            take(MergeSide::Incoming),
                        ),
                    ],
                )
            }
        };
        let colors = colors(cx);
        let choices = choices.into_iter().map(|(label, about, event)| {
            let about = about.trim_end_matches([' ', '·']).to_owned();
            v_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(ui(8.))
                .child(
                    Button::new(label)
                        .outline()
                        .label(label)
                        .disabled(self.is_read_only)
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone()))),
                )
                .child(div().w_full().truncate().text_color(colors.secondary).child(about))
        });
        let choices: Vec<_> = choices.collect();
        let title = SharedString::from(title);
        card("conflict", "Conflito", cx)
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w(ui(460.))
                    .gap(ui(12.))
                    .child(
                        h_flex()
                            .gap(ui(8.))
                            .child(
                                Icon::new(AppIcon::Warning)
                                    .size(ui(20.))
                                    .text_color(colors.conflict),
                            )
                            .child(
                                div()
                                    .id("conflict-title")
                                    .role(Role::Heading)
                                    .aria_label(title.clone())
                                    .font_semibold()
                                    .text_size(ui(16.))
                                    .child(title)
                                    .test_support(),
                            ),
                    )
                    .child(div().text_color(colors.secondary).child(text))
                    .child(
                        h_flex().w_full().pt(ui(8.)).gap(ui(12.)).items_start().children(choices),
                    ),
            )
            .into_any_element()
    }
}
