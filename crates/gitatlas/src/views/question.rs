//! What Git and SSH ask in the middle of an operation: the user and the password, the passphrase
//! of a key or whether to trust a server.

use gitatlas_core::{
    accounts::Place,
    vcs::git::{Keeper, Question},
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div, px,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::forms::{footer, labeled, problem},
};

/// What was typed. It has no `Debug`, so that no message ever shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    pub username: String,
    pub secret: String,
    /// Git may keep it for the next time.
    pub keep: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum QuestionEvent {
    Answer(Answer),
    /// The server is who it says it is.
    Trust,
    /// Connect an account there instead.
    UseSsh(Place),
    Cancel,
}

pub struct QuestionView {
    question: Question,
    /// As in "Para buscar em loja.".
    purpose: SharedString,
    keeper: Option<Keeper>,
    /// The one before was not right.
    is_again: bool,
    username: Entity<InputState>,
    secret: Entity<InputState>,
    keep: bool,
}

impl EventEmitter<QuestionEvent> for QuestionView {}

/// The server of an address, without what comes before and after it.
fn server(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

impl QuestionView {
    pub fn new(
        question: Question,
        purpose: impl Into<SharedString>,
        keeper: Option<Keeper>,
        is_again: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let known = match &question {
            Question::Password { username, .. } => username.clone().unwrap_or_default(),
            _ => String::new(),
        };
        let username = cx.new(|cx| InputState::new(window, cx).default_value(known));
        let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.subscribe_in(&username, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.secret.update(cx, |secret, cx| secret.focus(window, cx));
            }
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe(&secret, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            _ => cx.notify(),
        })
        .detach();
        let purpose = purpose.into();
        Self { question, purpose, keeper, is_again, username, secret, keep: false }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let field = match self.question {
            Question::Username { .. } => &self.username,
            Question::Trust { .. } | Question::Touch => return,
            _ => &self.secret,
        };
        field.update(cx, |field, cx| field.focus(window, cx));
    }

    pub fn title(&self) -> SharedString {
        match &self.question {
            Question::Username { url } | Question::Password { url, .. } => {
                format!("Entrar em {}", server(url)).into()
            }
            Question::Passphrase { key } => {
                let name = key.rsplit('/').next().unwrap_or(key);
                format!("Abrir a chave {name}").into()
            }
            Question::Trust { host, .. } => format!("Confiar em {host}?").into(),
            Question::Touch => "Toque na sua chave de segurança".into(),
            Question::Other(_) => "O servidor pede uma resposta".into(),
        }
    }

    fn can_submit(&self, cx: &Context<Self>) -> bool {
        let is_filled = |input: &Entity<InputState>| !input.read(cx).value().is_empty();
        match self.question {
            // Some servers want a token as the user, and no password.
            Question::Username { .. } => is_filled(&self.username),
            Question::Trust { .. } | Question::Touch => false,
            _ => is_filled(&self.secret),
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.can_submit(cx) {
            cx.emit(QuestionEvent::Answer(Answer {
                username: self.username.read(cx).value().trim().to_owned(),
                secret: self.secret.read(cx).value().to_string(),
                keep: self.keep,
            }));
        }
    }

    fn render_about(&self, cx: &Context<Self>) -> AnyElement {
        let purpose = &self.purpose;
        let text: SharedString = match &self.question {
            Question::Username { .. } | Question::Password { .. } => {
                format!("{purpose} O GitAtlas passa ao Git e não guarda.").into()
            }
            Question::Passphrase { .. } => {
                format!("{purpose} O GitAtlas passa a frase ao SSH e não guarda.").into()
            }
            Question::Trust { .. } => {
                "É a primeira conexão com este servidor. Compare a impressão \
                                       digital com a que ele publica."
                    .into()
            }
            Question::Touch => format!("{purpose} A chave espera o seu toque.").into(),
            Question::Other(text) => format!("{purpose}\n{text}").into(),
        };
        div().text_color(colors(cx).secondary).child(text).into_any_element()
    }

    /// What the user compares, in letters that do not look like others.
    fn render_fingerprint(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let Question::Trust { algorithm, fingerprint, .. } = &self.question else { return None };
        let colors = colors(cx);
        let shown = v_flex()
            .id("fingerprint")
            .aria_label(format!("{algorithm} {fingerprint}"))
            .p(ui(12.))
            .rounded(px(6.))
            .bg(colors.editor)
            // It fits in one line.
            .text_size(ui(12.))
            .font_family(cx.theme().mono_font_family.clone())
            .child(algorithm.clone())
            .child(fingerprint.clone())
            .test_support();
        Some(shown.into_any_element())
    }

    fn render_fields(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let editor = colors(cx).editor;
        let mut fields = Vec::new();
        let (is_login, is_known, name) = match self.question {
            Question::Username { .. } => (true, false, "Senha ou token"),
            Question::Password { .. } => (true, true, "Senha ou token"),
            Question::Passphrase { .. } => (false, false, "Frase da chave"),
            Question::Other(_) => (false, false, "Resposta"),
            Question::Trust { .. } | Question::Touch => return fields,
        };
        if is_login {
            let input = Input::new(&self.username).id("question-username").aria_label("Usuário");
            let field = labeled("Usuário", input.disabled(is_known).bg(editor));
            fields.push(field.into_any_element());
        }
        let input = Input::new(&self.secret).id("question-secret").aria_label(name).bg(editor);
        fields.push(labeled(name, input.mask_toggle()).into_any_element());
        fields
    }

    /// A key takes the place of the password for good.
    fn render_ssh(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (Question::Username { url } | Question::Password { url, .. }) = &self.question else {
            return None;
        };
        // The port of the pages is not the one of SSH.
        let host = server(url).split(':').next().filter(|_| url.starts_with("http"))?;
        let place = Place::new(host, "")?;
        let button = Button::new("use-ssh")
            .icon(Icon::new(AppIcon::PersonKey).size(ui(16.)))
            .label("Usar SSH")
            .accessibility_label("Usar SSH")
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(QuestionEvent::UseSsh(place.clone()));
            }));
        let about = "Com uma chave, este servidor não pede mais senha.";
        let row = h_flex()
            .gap(ui(12.))
            .child(div().flex_1().min_w_0().text_color(colors(cx).secondary).child(about))
            .child(button);
        Some(row.into_any_element())
    }

    /// Only Git keeps passwords, and only the ones of an address of the web.
    fn render_keep(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (Question::Username { url } | Question::Password { url, .. }) = &self.question else {
            return None;
        };
        if !url.starts_with("http") {
            return None;
        }
        let label = match self.keeper {
            Some(Keeper::Vault) => "Guardar no cofre do sistema, pelo Git",
            Some(Keeper::File) => "Guardar em um arquivo de texto, pelo Git",
            Some(Keeper::Memory) => "Lembrar por alguns minutos, pelo Git",
            None => {
                let text = "Este Git não guarda senhas: ela vale só para esta vez.";
                let note = div()
                    .id("not-kept")
                    .aria_label(text)
                    .text_size(ui(12.))
                    .text_color(colors(cx).secondary)
                    .child(text)
                    .test_support();
                return Some(note.into_any_element());
            }
        };
        let keep = Checkbox::new("keep").label(label).checked(self.keep);
        let keep = keep.on_click(cx.listener(|this, checked: &bool, _, cx| {
            this.keep = *checked;
            cx.notify();
        }));
        Some(keep.into_any_element())
    }
}

impl Render for QuestionView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let again = self.is_again.then(|| "Não era esta. Tente de novo.".into());
        let submit = |label: &'static str| {
            Button::new("question-submit").primary().label(label).accessibility_label(label)
        };
        let submit = match self.question {
            Question::Trust { .. } => Some(
                submit("Confiar e continuar")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(QuestionEvent::Trust))),
            ),
            Question::Touch => None,
            _ => {
                let label = match self.question {
                    Question::Passphrase { .. } => "Abrir a chave",
                    Question::Other(_) => "Responder",
                    _ => "Entrar",
                };
                let submit = submit(label).disabled(!self.can_submit(cx));
                Some(submit.on_click(cx.listener(|this, _, _, cx| this.submit(cx))))
            }
        };
        let cancel = cx.listener(|_: &mut Self, _: &_, _, cx| cx.emit(QuestionEvent::Cancel));
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(self.render_about(cx))
            .children(self.render_fingerprint(cx))
            .children(self.render_fields(cx))
            .children(problem(again.as_ref(), cx))
            .children(self.render_keep(cx))
            .children(self.render_ssh(cx))
            .child(footer(cancel, submit))
    }
}

#[cfg(test)]
mod tests {
    use super::server;

    #[test]
    fn the_server_is_what_the_user_recognizes() {
        assert_eq!(server("https://github.com"), "github.com");
        assert_eq!(server("https://git.empresa.com:8443/loja.git"), "git.empresa.com:8443");
        assert_eq!(server("ssh://servidor"), "servidor");
    }
}
