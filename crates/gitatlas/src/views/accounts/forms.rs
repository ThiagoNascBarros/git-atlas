//! The questions about an account that open over the window.

use gitatlas_core::accounts::{Account, Place};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
};

use super::of;
use crate::{
    theme::{colors, ui},
    views::forms::{footer, labeled, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerFormEvent {
    Enter(Place),
    Close,
}

/// Where the account is, when it is not the first one of a known site.
pub struct ServerForm {
    server: Entity<InputState>,
    nickname: Entity<InputState>,
    /// What goes in the addresses of the accounts there are.
    taken: Vec<String>,
    problem: Option<SharedString>,
}

impl EventEmitter<ServerFormEvent> for ServerForm {}

impl ServerForm {
    pub fn new(taken: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |placeholder: &'static str| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe(&field, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            field
        };
        let (server, nickname) = (field("git.empresa.com"), field("trabalho"));
        Self { server, nickname, taken, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.server.update(cx, |field, cx| field.focus(window, cx));
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let (server, nickname) = (self.server.read(cx).value(), self.nickname.read(cx).value());
        if server.trim().is_empty() {
            return;
        }
        self.problem = match (Place::new(&server, ""), Place::new(&server, &nickname)) {
            (None, _) => Some("Escreva só o nome do servidor, como em git.empresa.com.".into()),
            (_, None) => Some("O apelido só pode ter letras, números, - _ e .".into()),
            (_, Some(place)) if self.taken.contains(&place.host) => Some(match place.is_main() {
                true => "Já há uma conta neste servidor. Dê um apelido para a segunda.".into(),
                false => "Já há uma conta com este apelido.".into(),
            }),
            (_, Some(place)) => {
                cx.emit(ServerFormEvent::Enter(place));
                None
            }
        };
        cx.notify();
    }
}

impl Render for ServerForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let field = |state: &Entity<InputState>, id: &'static str, name: &'static str| {
            labeled(name, Input::new(state).id(id).aria_label(name).bg(colors.editor))
        };
        let nickname = self.nickname.read(cx).value();
        let about = match nickname.trim() {
            "" => {
                "Só para uma segunda conta no mesmo servidor: diz ao Git qual das duas usar.".into()
            }
            name => {
                format!("Os endereços desta conta começam com git@{name}: no lugar do servidor.")
            }
        };
        let submit = Button::new("enter-server")
            .primary()
            .label("Continuar")
            .accessibility_label("Continuar")
            .disabled(self.server.read(cx).value().trim().is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        let close = cx.listener(|_: &mut Self, _: &_, _, cx| cx.emit(ServerFormEvent::Close));
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(field(&self.server, "server", "Servidor"))
            .child(
                field(&self.nickname, "nickname", "Apelido (opcional)")
                    .child(div().text_color(colors.secondary).child(about)),
            )
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(close, submit))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectFormEvent {
    /// Whether the key goes too.
    Disconnect(bool),
    Close,
}

pub struct DisconnectForm {
    place: Place,
    key: SharedString,
    /// It was made for this account and no other uses it.
    can_delete: bool,
    deletes: bool,
}

impl EventEmitter<DisconnectFormEvent> for DisconnectForm {}

impl DisconnectForm {
    pub fn new(account: &Account, key: String, can_delete: bool) -> Self {
        Self { place: account.place.clone(), key: key.into(), can_delete, deletes: false }
    }

    pub fn title(&self) -> SharedString {
        format!("Desconectar {}?", of(&self.place)).into()
    }
}

impl Render for DisconnectForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let about = format!(
            "O GitAtlas tira do ~/.ssh/config o que escreveu para esta conta. A chave {} continua \
             aceita no site até você a apagar lá.",
            self.key
        );
        let deletes = self.can_delete.then(|| {
            Checkbox::new("delete-key")
                .label("Apagar também a chave deste computador")
                .checked(self.deletes)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.deletes = *checked;
                    cx.notify();
                }))
        });
        let submit = Button::new("disconnect")
            .danger()
            .label("Desconectar")
            .accessibility_label("Desconectar")
            .on_click(cx.listener(|this, _, _, cx| {
                cx.emit(DisconnectFormEvent::Disconnect(this.deletes));
            }));
        let close = cx.listener(|_: &mut Self, _: &_, _, cx| cx.emit(DisconnectFormEvent::Close));
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(div().text_color(colors(cx).secondary).child(about))
            .children(deletes)
            .child(footer(close, submit))
    }
}
