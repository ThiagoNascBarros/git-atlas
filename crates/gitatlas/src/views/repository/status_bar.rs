//! The line at the bottom: where the repository is, and the theme.

use gitatlas_core::config::ThemeChoice;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{Icon, button::ButtonVariants as _, h_flex},
    div,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    text::{branch, count},
    theme::{colors, is_dark, ui},
    views::motion::IconButton,
};

impl RepositoryView {
    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (icon, name, other) = match is_dark(cx) {
            true => (AppIcon::Moon, "Escuro", ThemeChoice::Light),
            false => (AppIcon::Sun, "Claro", ThemeChoice::Dark),
        };
        let colors = colors(cx);
        let status = &self.status;
        let current = self.references.read(cx).references().current();
        let from = status.bisect.as_ref().filter(|_| current.is_none());
        let from = from.map(|it| format!("Saiu de {}", it.from_name()));
        let server = current.map(|branch| match &branch.upstream {
            None => "Só neste computador".to_owned(),
            Some(upstream) if branch.upstream_gone => format!("{upstream} foi apagada no remoto"),
            Some(upstream) if (branch.ahead, branch.behind) == (0, 0) => {
                format!("Igual a {upstream}")
            }
            Some(upstream) => {
                format!("{} para enviar, {} para puxar de {upstream}", branch.ahead, branch.behind)
            }
        });
        let server = server.or(from);
        let changed = match status.changed_files() {
            0 => "Nenhum arquivo alterado".to_owned(),
            changed => count(changed, "arquivo alterado", "arquivos alterados"),
        };
        let read_only = self.read_only.map(|version| {
            let text = format!("Só leitura: o Git {version} é antigo demais");
            h_flex()
                .id("read-only")
                .aria_label(text.clone())
                .gap(ui(6.))
                .text_color(colors.warning)
                .child(Icon::new(AppIcon::Warning).size(ui(14.)))
                .child(text)
                .test_support()
        });
        h_flex()
            .flex_none()
            .h(ui(26.))
            .px(ui(12.))
            .gap(ui(16.))
            .text_size(ui(12.))
            .child(
                h_flex()
                    .id("current-branch")
                    .aria_label(format!("Branch atual: {}", branch(status)))
                    .min_w_0()
                    .gap(ui(6.))
                    .text_color(colors.info_text)
                    .child(Icon::new(AppIcon::Branch).size(ui(14.)))
                    .child(div().truncate().child(branch(status)))
                    .test_support(),
            )
            .children(server.map(|text| {
                let label = div().id("server-distance").aria_label(text.clone());
                label.min_w_0().truncate().child(text).test_support()
            }))
            .child(div().flex_none().child(changed))
            .children(read_only)
            .child(div().flex_1())
            .children(self.render_server_status(cx))
            .child(
                IconButton::new("theme", icon)
                    .icon_size(14.)
                    .style(|button| {
                        button
                            .ghost()
                            .h(ui(20.))
                            .px(ui(6.))
                            .accessibility_label(format!("Tema: {name}"))
                            .tooltip("Trocar entre claro e escuro")
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RepositoryEvent::Theme(other));
                    }))
                    .content(6., name),
            )
    }
}
