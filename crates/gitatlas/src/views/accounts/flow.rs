//! The way to connect an account, one step below the other, with who does each one.

use std::path::{Path, PathBuf};

use gitatlas_core::accounts::{Account, DeviceCode, Place, Site};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        switch::Switch,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{AccountsEvent, AccountsView, Found, at, card, emblem, of};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::{forms::problem, motion::working, settings::row, widgets::choice},
};

/// `ssh-keygen` refuses the ones that are shorter.
const SHORTEST: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Authorize,
    Key,
    Send,
    Test,
    /// Only with a key that got in.
    Configure,
}

/// What the user chose. It has no `Debug`, so that no message ever shows the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Plan {
    pub place: Place,
    /// `None` makes a new one.
    pub key: Option<PathBuf>,
    pub password: Option<String>,
    pub swaps_https: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum At {
    /// Still choosing.
    Before,
    Running(Step),
    Failed(Step, SharedString),
    Done,
}

pub struct Flow {
    place: Place,
    found: Found,
    /// The one whose key is being changed.
    old: Option<Account>,
    makes_key: bool,
    protects: bool,
    password: Entity<InputState>,
    swaps_https: bool,
    shows_changes: bool,
    at: At,
    code: Option<DeviceCode>,
    /// The key for the user to paste.
    public: Option<String>,
    _typing: Subscription,
}

impl Flow {
    pub fn new(
        place: Place,
        found: Found,
        old: Option<Account>,
        swaps_https: bool,
        window: &mut Window,
        cx: &mut Context<AccountsView>,
    ) -> Self {
        let password =
            cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("5 letras ou mais"));
        let typing = cx.subscribe(&password, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.begin(cx),
            _ => cx.notify(),
        });
        let swaps_https = swaps_https || old.as_ref().is_some_and(|it| it.swaps_https);
        Self {
            swaps_https: swaps_https && place.https().is_some(),
            place,
            makes_key: true,
            protects: found.can_protect,
            found,
            old,
            password,
            shows_changes: false,
            at: At::Before,
            code: None,
            public: None,
            _typing: typing,
        }
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    fn steps(&self) -> &'static [Step] {
        match self.found.can_send {
            true => &[Step::Authorize, Step::Key, Step::Send, Step::Test, Step::Configure],
            // The user enters in the same page where the key is pasted.
            false => &[Step::Key, Step::Send, Step::Test, Step::Configure],
        }
    }

    pub fn set_makes_key(&mut self, makes: bool) {
        self.makes_key = makes;
    }

    pub fn run(&mut self, step: Step) {
        self.at = At::Running(step);
        if step != Step::Authorize {
            self.code = None;
        }
    }

    pub fn ask_code(&mut self, code: DeviceCode) {
        self.code = Some(code);
    }

    pub fn ask_paste(&mut self, public: String) {
        self.public = Some(public);
    }

    pub fn failed(&mut self, step: Step, problem: String) {
        self.code = None;
        self.at = At::Failed(step, problem.into());
    }

    pub fn done(&mut self) {
        self.at = At::Done;
    }

    /// The key it uses, or the one it will make.
    fn key(&self) -> &Path {
        let chosen = self.found.key.as_ref().filter(|_| !self.makes_key);
        chosen.unwrap_or(&self.found.new_key)
    }

    fn plan(&self, cx: &Context<AccountsView>) -> Option<Plan> {
        let password = match self.makes_key && self.protects {
            true => Some(self.password.read(cx).value().to_string())
                .filter(|password| password.chars().count() >= SHORTEST)
                .map(Some)?,
            false => None,
        };
        let key = if self.makes_key { None } else { self.found.key.clone() };
        Some(Plan { place: self.place.clone(), key, password, swaps_https: self.swaps_https })
    }

    /// What it is called, and who does it.
    fn describe(&self, step: Step, short: &str) -> (&'static str, String, &'static str) {
        let (you, app) = ("Você", "App");
        let place = at(&self.place);
        match step {
            Step::Authorize => {
                let about = format!("Entre {place} e confirme. O app espera aqui.");
                ("Autorizar no navegador", about, you)
            }
            Step::Key if self.makes_key => {
                let about = format!("Uma chave só para esta conta, em {short}.");
                ("Criar a chave SSH", about, app)
            }
            Step::Key => {
                ("Ler a sua chave SSH", format!("Usa {short}, sem alterar o arquivo."), app)
            }
            Step::Send if self.found.can_send => {
                let about = format!("Vai direto para a sua conta {place}.");
                ("Enviar a chave pública", about, app)
            }
            Step::Send => {
                let about = match self.place.site() {
                    Some(_) => "O app copia a chave e abre a página certa. Você cola.",
                    None => "O app copia a chave. Você cola na sua conta.",
                };
                ("Enviar a chave pública", about.to_owned(), you)
            }
            Step::Configure => {
                let about = "Diz ao SSH para usar a chave neste servidor.".to_owned();
                ("Configurar este computador", about, app)
            }
            Step::Test => {
                let about = format!("Confere a identidade de {} e entra.", self.place.server);
                ("Testar a conexão", about, app)
            }
        }
    }
}

impl AccountsView {
    fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(flow) = self.flow.as_ref().filter(|flow| flow.at == At::Before) else { return };
        match flow.plan(cx) {
            Some(plan) => cx.emit(AccountsEvent::Begin(plan)),
            None => cx.notify(),
        }
    }

    pub(super) fn render_flow(&self, cx: &mut Context<Self>) -> Div {
        let Some(flow) = &self.flow else { return div() };
        let back = Button::new("back-to-accounts")
            .ghost()
            .icon(Icon::new(AppIcon::ArrowLeft).size(ui(16.)))
            .label("Contas")
            .accessibility_label("Voltar para as contas")
            .on_click(cx.listener(|this, _, _, cx| this.leave(cx)));
        let name = flow.place.name();
        let (title, about) = match (&flow.at, &flow.old) {
            (At::Done, _) => {
                (format!("{name} conectado"), "Já dá para clonar, puxar e enviar por SSH.")
            }
            (_, old) => {
                let title = match old {
                    Some(_) => format!("Trocar a chave {}", of(&flow.place)),
                    None => format!("Entrar {}", at(&flow.place)),
                };
                let about = match flow.found.can_send {
                    true => "Você faz só o primeiro passo. O app cuida do resto.",
                    false => "Você faz um passo: colar a chave. O app cuida dos outros três.",
                };
                (title, about)
            }
        };
        let heading = h_flex().gap(ui(16.)).child(emblem(&flow.place, cx)).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(ui(24.))
                        .line_height(ui(32.))
                        .font_semibold()
                        .child(title.clone()),
                )
                .child(div().text_color(colors(cx).secondary).child(about)),
        );
        let heading = heading.when(flow.at == At::Done, |heading| {
            // Whoever does not see the screen hears that it worked.
            heading.child(div().id("flow-done").role(Role::Status).aria_label(title).test_support())
        });
        v_flex()
            .child(h_flex().ml(ui(-12.)).child(back))
            .child(heading)
            .child(self.render_steps(flow, cx))
            .children(self.render_code(flow, cx))
            .children(self.render_paste(flow, cx))
            .children(self.render_failure(flow, cx))
            .children((flow.at == At::Before).then(|| self.render_choices(flow, cx)))
            .children((flow.at == At::Done).then(|| self.render_done(flow, cx)))
    }

    fn render_steps(&self, flow: &Flow, cx: &Context<Self>) -> Div {
        let colors = colors(cx);
        let steps = flow.steps();
        let now = match &flow.at {
            At::Before => None,
            At::Running(step) | At::Failed(step, _) => steps.iter().position(|it| it == step),
            At::Done => Some(steps.len()),
        };
        let has_failed = matches!(flow.at, At::Failed(..));
        // While the user does their part, the app is not working.
        let is_mine =
            flow.code.is_some() || (flow.public.is_some() && flow.at == At::Running(Step::Send));
        let short = self.computer.short(flow.key());
        let rows = steps.iter().enumerate().map(|(number, step)| {
            let is_now = now == Some(number);
            let (title, about, who) = flow.describe(*step, &short);
            let icon = |icon: AppIcon| Icon::new(icon).size(ui(20.));
            let mark = match () {
                () if now.is_some_and(|now| number < now) => {
                    icon(AppIcon::Checkmark).text_color(colors.success).into_any_element()
                }
                () if is_now && has_failed => {
                    icon(AppIcon::Error).text_color(colors.danger).into_any_element()
                }
                () if is_now && !is_mine => working("step-working", 20., cx),
                () => div()
                    .flex()
                    .size(ui(20.))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(if is_now { colors.accent } else { colors.control })
                    .text_size(ui(12.))
                    .child((number + 1).to_string())
                    .into_any_element(),
            };
            h_flex()
                .items_start()
                .px(ui(16.))
                .py(ui(12.))
                .gap(ui(12.))
                .when(number > 0, |row| row.border_t_1().border_color(colors.border))
                .when(is_now, |row| row.bg(colors.selected))
                .child(div().flex_none().child(mark))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_semibold().child(title))
                        .child(div().text_color(colors.secondary).child(about)),
                )
                .child(div().flex_none().text_color(colors.secondary).child(who))
        });
        card(cx).overflow_hidden().children(rows.collect::<Vec<_>>())
    }

    /// The code that the page of the site asks for.
    fn render_code(&self, flow: &Flow, cx: &Context<Self>) -> Option<Div> {
        let code = flow.code.as_ref()?;
        let text = SharedString::from(code.user_code.clone());
        let (copied, page) = (code.user_code.clone(), code.page().to_owned());
        let open = Button::new("open-site")
            .primary()
            .icon(Icon::new(AppIcon::GlobeForward).size(ui(16.)))
            .label(format!("Copiar o código e abrir o {}", flow.place.name()))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AccountsEvent::Copy(copied.clone(), "Código copiado"));
                cx.emit(AccountsEvent::Open(page.clone()));
            }));
        let shown = card(cx)
            .p(ui(16.))
            .gap(ui(12.))
            .child(div().text_color(colors(cx).secondary).child("O site pede este código:"))
            .child(
                div()
                    .id("user-code")
                    .aria_label(text.clone())
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(ui(28.))
                    .line_height(ui(36.))
                    .child(text)
                    .test_support(),
            )
            .child(h_flex().child(open));
        Some(shown)
    }

    fn render_paste(&self, flow: &Flow, cx: &Context<Self>) -> Option<Div> {
        let is_waiting = flow.at == At::Running(Step::Send);
        if flow.found.can_send || !(is_waiting || matches!(flow.at, At::Failed(Step::Test, _))) {
            return None;
        }
        let (public, colors) = (flow.public.clone()?, colors(cx));
        let site = flow.place.site();
        let copied = public.clone();
        let copy = Button::new("copy-key")
            .icon(Icon::new(AppIcon::Copy).size(ui(16.)))
            .label("Copiar chave")
            .accessibility_label("Copiar chave")
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AccountsEvent::Copy(copied.clone(), "Chave copiada"));
            }));
        let open = site.map(|site| {
            let copied = public.clone();
            Button::new("open-keys")
                .icon(Icon::new(AppIcon::GlobeForward).size(ui(16.)))
                .label("Abrir a página de chaves")
                .accessibility_label("Abrir a página de chaves")
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(AccountsEvent::Copy(copied.clone(), "Chave copiada"));
                    cx.emit(AccountsEvent::Open(site.keys_page().to_owned()));
                }))
        });
        let pasted = is_waiting.then(|| {
            Button::new("pasted")
                .primary()
                .label("Já colei")
                .accessibility_label("Já colei")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AccountsEvent::GoOn)))
        });
        let about = match site {
            Some(Site::GitHub) => "Na página, dê um nome, cole em Key e clique em Add SSH key.",
            Some(Site::GitLab) => "Na página, clique em Add new key, cole em Key e salve.",
            Some(Site::Bitbucket) => "Na página, clique em Add key, cole em Key e salve.",
            None => "Procure a página de chaves SSH da sua conta, cole e salve.",
        };
        let about = format!("{about} É a chave pública, que pode ser vista por outros.");
        let shown = card(cx)
            .p(ui(16.))
            .gap(ui(12.))
            .child(div().font_semibold().child(format!("Cole a chave {}", at(&flow.place))))
            .child(div().text_color(colors.secondary).child(about))
            .child(
                div()
                    .px(ui(12.))
                    .py(ui(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(ui(12.))
                    .truncate()
                    .child(public),
            )
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(copy)
                    .children(open)
                    .child(div().flex_1())
                    .children(pasted),
            );
        Some(shown)
    }

    fn render_failure(&self, flow: &Flow, cx: &Context<Self>) -> Option<Div> {
        let At::Failed(_, why) = &flow.at else { return None };
        let again = Button::new("again")
            .primary()
            .label("Tentar de novo")
            .accessibility_label("Tentar de novo")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AccountsEvent::GoOn)));
        let shown = v_flex().gap(ui(12.)).children(problem(Some(why), cx));
        Some(shown.child(h_flex().child(again)))
    }

    fn render_choices(&self, flow: &Flow, cx: &mut Context<Self>) -> Div {
        let change = |change: fn(&mut Flow, bool)| {
            cx.listener(move |this: &mut Self, on: &bool, _: &mut Window, cx| {
                this.change_flow(|flow| change(flow, *on), cx);
            })
        };
        let protect = Switch::new("protect-key")
            .checked(flow.protects)
            .accessibility_label("Proteger com senha")
            .on_click(change(|flow, on| flow.protects = on));
        let swap = Switch::new("swap-https")
            .checked(flow.swaps_https)
            .accessibility_label("Trocar HTTPS por SSH")
            .on_click(change(|flow, on| flow.swaps_https = on));
        let (can_swap, asks) =
            (flow.place.https().is_some(), flow.makes_key && flow.found.can_protect);
        let mut options = card(cx);
        let about: SharedString = match (&flow.found.key, flow.makes_key) {
            (Some(key), false) => format!("Encontrada em {}.", self.computer.short(key)).into(),
            _ => "Uma para cada conta, fácil de trocar depois.".into(),
        };
        let keys: AnyElement = match flow.found.key {
            Some(_) => {
                let keys = [(true, "Criar nova"), (false, "Usar a que tenho")];
                let makes_key = flow.makes_key;
                choice("Chave SSH", &keys, makes_key, cx, |makes, cx| {
                    cx.emit(AccountsEvent::MakeKey(makes));
                })
            }
            None => div().text_color(colors(cx).secondary).child("Nova").into_any_element(),
        };
        options = options.child(row("Chave SSH", about, !asks && !can_swap, keys, cx));
        if asks {
            let about = match flow.found.has_vault {
                true => {
                    "O cofre de senhas do sistema guarda, e o GitAtlas não pergunta de novo. No \
                     terminal, o SSH pode pedir."
                }
                false => {
                    "O SSH pede a cada conexão. Para o cofre de senhas do sistema guardar, instale \
                     o pacote libsecret-tools."
                }
            };
            let is_last = !can_swap && !flow.protects;
            let protect = protect.into_any_element();
            options = options.child(row("Proteger com senha", about, is_last, protect, cx));
            if flow.protects {
                let field = Input::new(&flow.password)
                    .id("key-password")
                    .aria_label("Senha da chave")
                    .bg(colors(cx).editor)
                    .mask_toggle();
                let field = div().w(ui(280.)).child(field).into_any_element();
                let about = "Só abre a chave. Não é a senha do site.";
                options = options.child(row("Senha da chave", about, !can_swap, field, cx));
            }
        }
        if can_swap {
            let about = "Endereços https:// deste servidor passam a usar a chave, em todos os \
                         repositórios.";
            let swap = swap.into_any_element();
            options = options.child(row("Trocar HTTPS por SSH", about, true, swap, cx));
        }
        let changes =
            Button::new("changes").ghost().icon(Icon::new(AppIcon::DocumentText).size(ui(16.)));
        let label = match flow.shows_changes {
            true => "Esconder o que muda no computador",
            false => "Ver o que muda no computador",
        };
        let changes = changes.label(label).accessibility_label(label).on_click(cx.listener(
            |this, _, _, cx| {
                this.change_flow(|flow| flow.shows_changes = !flow.shows_changes, cx);
            },
        ));
        let label = match flow.old {
            Some(_) => "Trocar a chave".to_owned(),
            None => format!("Entrar {}", at(&flow.place)),
        };
        let begin = Button::new("begin")
            .primary()
            .icon(Icon::new(AppIcon::PersonKey).size(ui(16.)))
            .label(label.clone())
            .accessibility_label(label)
            .map(|button| {
                use gpui_kit::component::Disableable as _;
                button.disabled(flow.plan(cx).is_none())
            })
            .on_click(cx.listener(|this, _, _, cx| this.begin(cx)));
        v_flex()
            .gap(ui(12.))
            .child(options)
            .child(h_flex().ml(ui(-12.)).child(changes))
            .children(flow.shows_changes.then(|| self.render_changes(flow, cx)))
            .child(
                h_flex().gap(ui(12.)).child(begin).child(
                    div()
                        .text_color(colors(cx).secondary)
                        .child("A chave privada nunca sai deste computador."),
                ),
            )
    }

    /// Line by line, so that nothing in the files of the user is a surprise.
    fn render_changes(&self, flow: &Flow, cx: &Context<Self>) -> Div {
        let colors = colors(cx);
        let mut lines = vec!["# ~/.ssh/config, com cópia do arquivo antigo".to_owned()];
        lines.extend(self.computer.preview(&flow.place, flow.key()));
        if flow.swaps_https
            && let Some(https) = flow.place.https()
        {
            lines.extend([
                String::new(),
                "# ~/.gitconfig".to_owned(),
                format!("[url \"{}\"]", flow.place.ssh()),
                format!("  insteadOf = {https}"),
            ]);
        }
        let lines = lines.into_iter().enumerate().map(|(number, line)| {
            let is_comment = line.starts_with('#');
            div()
                .id(("change", number))
                .aria_label(line.clone())
                .min_h(ui(20.))
                .when(is_comment, |it| it.text_color(colors.secondary))
                // Spaces at the start would be lost.
                .child(line.replace("  ", "\u{a0}\u{a0}"))
                .test_support()
        });
        v_flex()
            .px(ui(16.))
            .py(ui(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor)
            .font_family(cx.theme().mono_font_family.clone())
            .text_size(ui(12.))
            .children(lines.collect::<Vec<_>>())
    }

    fn render_done(&self, flow: &Flow, cx: &Context<Self>) -> Div {
        let mut about = "Vale também para o Git no terminal.".to_owned();
        if let Some(old) = flow.old.as_ref().filter(|old| old.key != flow.key()) {
            let key = self.computer.short(&old.key);
            about = format!(
                "{about} A chave antiga, {key}, continua aceita no site até você a apagar lá."
            );
        }
        let close = Button::new("finish")
            .primary()
            .label("Concluir")
            .accessibility_label("Concluir")
            .on_click(cx.listener(|this, _, _, cx| this.leave(cx)));
        h_flex()
            .gap(ui(12.))
            .child(close)
            .child(div().flex_1().min_w_0().text_color(colors(cx).secondary).child(about))
    }
}
