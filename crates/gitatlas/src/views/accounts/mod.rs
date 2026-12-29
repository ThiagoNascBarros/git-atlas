//! The accounts of the user: which are connected, and the way to connect one.

pub mod flow;
pub mod forms;

use std::{collections::BTreeMap, path::PathBuf};

use gitatlas_core::accounts::{Account, Computer, Place, Site};
use gpui_kit::{
    AnyElement, App, Context, Div, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use self::flow::{Flow, Plan};
use super::motion::working;
use crate::{
    assets::{AppIcon, Logo},
    theme::{colors, ui},
};

#[derive(Clone, PartialEq, Eq)]
pub enum AccountsEvent {
    /// Another account, or a server that is not of the known sites.
    Add,
    /// Show the way to connect this one.
    Enter(Place),
    /// Make a new key, instead of using one that exists.
    MakeKey(bool),
    Begin(Plan),
    /// The user did their part, or wants to try again.
    GoOn,
    /// Leave the way, finished or not.
    Leave,
    /// With what to say about it.
    Copy(String, &'static str),
    Open(String),
    Test(Place),
    Disconnect(Account),
}

/// How a server did when it was tested.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Waiting,
    Answered,
    /// With the reason.
    Refused(SharedString),
}

pub struct AccountsView {
    computer: Computer,
    accounts: Vec<Account>,
    /// By what goes in the address.
    answers: BTreeMap<String, Answer>,
    flow: Option<Flow>,
}

impl EventEmitter<AccountsEvent> for AccountsView {}

/// "no GitHub", or "em git.loja.com".
pub fn at(place: &Place) -> String {
    let article = if place.site().is_some() { "no" } else { "em" };
    format!("{article} {}", place.name())
}

/// "do GitHub", or "de git.loja.com".
pub fn of(place: &Place) -> String {
    let article = if place.site().is_some() { "do" } else { "de" };
    format!("{article} {}", place.name())
}

impl AccountsView {
    pub fn new(computer: Computer) -> Self {
        Self { computer, accounts: Vec::new(), answers: BTreeMap::new(), flow: None }
    }

    pub fn set_accounts(&mut self, accounts: Vec<Account>, cx: &mut Context<Self>) {
        self.accounts = accounts;
        cx.notify();
    }

    pub fn show_flow(&mut self, flow: Option<Flow>, cx: &mut Context<Self>) {
        self.flow = flow;
        cx.notify();
    }

    pub fn flow(&self) -> Option<&Flow> {
        self.flow.as_ref()
    }

    /// Does nothing once the user left.
    pub fn change_flow(&mut self, change: impl FnOnce(&mut Flow), cx: &mut Context<Self>) {
        if let Some(flow) = &mut self.flow {
            change(flow);
            cx.notify();
        }
    }

    pub fn answered(&mut self, host: &str, problem: Option<String>, cx: &mut Context<Self>) {
        let answer = problem.map_or(Answer::Answered, |it| Answer::Refused(it.into()));
        self.answers.insert(host.to_owned(), answer);
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(flow) = self.flow.take() {
            // It was about the key there was.
            self.answers.remove(&flow.place().host);
        }
        cx.emit(AccountsEvent::Leave);
        cx.notify();
    }

    fn render_answer(&self, place: &Place, cx: &App) -> AnyElement {
        let colors = colors(cx);
        let name = place.name();
        let (icon, text) = match self.answers.get(&place.host) {
            None => {
                return div().text_color(colors.secondary).child("Ainda não").into_any_element();
            }
            Some(Answer::Waiting) => {
                let id = SharedString::from(format!("testing-{}", place.host));
                (working(id, 16., cx), "Testando".into())
            }
            Some(Answer::Answered) => {
                let icon = Icon::new(AppIcon::Checkmark).size(ui(16.)).text_color(colors.success);
                let who = if place.site().is_some() { "O " } else { "" };
                (icon.into_any_element(), format!("{who}{name} reconheceu você").into())
            }
            Some(Answer::Refused(why)) => {
                let icon = Icon::new(AppIcon::Error).size(ui(16.)).text_color(colors.danger);
                (icon.into_any_element(), why.clone())
            }
        };
        let text: SharedString = text;
        h_flex()
            .id(SharedString::from(format!("answer-{}", place.host)))
            .role(Role::Status)
            .aria_label(text.clone())
            .items_start()
            .gap(ui(6.))
            .child(div().flex_none().pt(ui(2.)).child(icon))
            .child(div().flex_1().min_w_0().child(text))
            .test_support()
            .into_any_element()
    }

    fn render_details(&self, account: &Account, cx: &Context<Self>) -> Div {
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let code = |text: String| {
            let code = div().font_family(mono.clone()).text_size(ui(12.)).truncate();
            code.child(text).into_any_element()
        };
        let place = &account.place;
        let detail = |name: &'static str, value: AnyElement| {
            h_flex()
                .items_start()
                .gap(ui(12.))
                .child(div().flex_none().w(ui(96.)).text_color(colors.secondary).child(name))
                .child(div().flex_1().min_w_0().child(value))
        };
        let details = v_flex()
            .px(ui(16.))
            .py(ui(12.))
            .gap(ui(4.))
            .border_t_1()
            .border_color(colors.border)
            .child(detail("Chave SSH", code(self.computer.short(&account.key))))
            .child(detail("Endereço", code(format!("git@{}", place.host))))
            .child(detail("Teste", self.render_answer(place, cx)));
        let id = |what: &str| SharedString::from(format!("{what}-{}", place.host));
        let button = |what: &str, icon: AppIcon, label: &'static str, about: String| {
            Button::new(id(what))
                .icon(Icon::new(icon).size(ui(16.)))
                .label(label)
                .accessibility_label(about)
        };
        let is_testing = self.answers.get(&place.host) == Some(&Answer::Waiting);
        let (tested, changed, left) = (place.clone(), place.clone(), account.clone());
        let about = format!("Testar a conexão com {}", with(place));
        let test = button("test", AppIcon::ArrowSync, "Testar conexão", about)
            .disabled(is_testing)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.answers.insert(tested.host.clone(), Answer::Waiting);
                cx.emit(AccountsEvent::Test(tested.clone()));
                cx.notify();
            }));
        let about = format!("Trocar a chave {}", of(place));
        let change = button("change", AppIcon::PersonKey, "Trocar chave", about).on_click(
            cx.listener(move |_, _, _, cx| cx.emit(AccountsEvent::Enter(changed.clone()))),
        );
        let about = format!("Desconectar {}", of(place));
        let leave = button("disconnect", AppIcon::PlugDisconnected, "Desconectar", about)
            .ghost()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AccountsEvent::Disconnect(left.clone()));
            }));
        let actions = h_flex()
            .px(ui(16.))
            .py(ui(12.))
            .gap(ui(8.))
            .border_t_1()
            .border_color(colors.border)
            .child(test)
            .child(change)
            .child(div().flex_1())
            .child(leave);
        v_flex().child(details).child(actions)
    }

    fn render_place(
        &self,
        place: &Place,
        account: Option<&Account>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let about: SharedString = match account {
            Some(Account { person: Some(person), .. }) => format!("Conectada como {person}").into(),
            Some(_) => "Conectada".into(),
            None => "Clonar, puxar e enviar sem digitar senha.".into(),
        };
        let is_refused = matches!(self.answers.get(&place.host), Some(Answer::Refused(_)));
        let side: AnyElement = match account {
            Some(_) if is_refused => div().into_any_element(),
            Some(_) => h_flex()
                .gap(ui(6.))
                .text_color(colors.success)
                .child(Icon::new(AppIcon::Checkmark).size(ui(16.)))
                .child("Pronta")
                .into_any_element(),
            None => {
                let entered = place.clone();
                Button::new(SharedString::from(format!("enter-{}", place.host)))
                    .icon(Icon::new(AppIcon::PersonKey).size(ui(16.)))
                    .label("Entrar")
                    .accessibility_label(format!("Entrar {}", at(place)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(AccountsEvent::Enter(entered.clone()));
                    }))
                    .into_any_element()
            }
        };
        card(cx)
            .child(
                h_flex()
                    .p(ui(16.))
                    .gap(ui(16.))
                    .child(emblem(place, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_semibold().text_size(ui(15.)).child(place.name()))
                            .child(
                                div()
                                    .id(SharedString::from(format!("about-{}", place.host)))
                                    .aria_label(about.clone())
                                    .text_color(colors.secondary)
                                    .child(about)
                                    .test_support(),
                            ),
                    )
                    .child(side),
            )
            .children(account.map(|account| self.render_details(account, cx)))
            .into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Div {
        let find = |place: &Place| self.accounts.iter().find(|it| it.place.host == place.host);
        let sites = Site::ALL.map(Place::from);
        let mut places: Vec<_> =
            sites.iter().map(|place| self.render_place(place, find(place), cx)).collect();
        for account in &self.accounts {
            if !sites.iter().any(|place| place.host == account.place.host) {
                places.push(self.render_place(&account.place, Some(account), cx));
            }
        }
        let colors = colors(cx);
        let other = "Segunda conta no mesmo site, GitHub Enterprise, GitLab próprio ou Bitbucket \
                     Data Center.";
        let add = Button::new("add-account")
            .icon(Icon::new(AppIcon::Add).size(ui(16.)))
            .label("Adicionar")
            .accessibility_label("Adicionar outra conta")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AccountsEvent::Add)));
        let add = card(cx).child(
            h_flex()
                .p(ui(16.))
                .gap(ui(16.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_semibold().child("Outra conta ou servidor próprio"))
                        .child(div().text_color(colors.secondary).child(other)),
                )
                .child(add),
        );
        let about = "Entre uma vez. Vale para todos os repositórios deste computador, no app e no \
                     terminal.";
        v_flex()
            .gap(ui(12.))
            .child(div().text_color(colors.secondary).child(about))
            .children(places)
            .child(add.mt(ui(12.)))
    }
}

/// "o GitHub", or "git.loja.com".
fn with(place: &Place) -> String {
    if place.site().is_some() { format!("o {}", place.name()) } else { place.name() }
}

fn card(cx: &App) -> Div {
    let colors = colors(cx);
    v_flex().max_w(ui(720.)).rounded(px(8.)).border_1().border_color(colors.border).bg(colors.panel)
}

/// The logo of the site, or a globe for the other servers.
fn emblem(place: &Place, cx: &App) -> Div {
    let icon = match place.site() {
        Some(site) => Icon::new(Logo::of(site)),
        None => Icon::new(AppIcon::Globe),
    };
    div()
        .flex()
        .flex_none()
        .size(ui(40.))
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(colors(cx).border)
        .bg(colors(cx).editor)
        .child(icon.size(ui(20.)))
}

impl Render for AccountsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.flow {
            Some(_) => self.render_flow(cx),
            None => self.render_list(cx),
        }
        .max_w(ui(720.))
        .when(self.flow.is_some(), |it| it.gap(ui(16.)))
    }
}

/// What the way needs to know about the computer before it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Where a new key would go.
    pub new_key: PathBuf,
    /// The best of the ones that exist.
    pub key: Option<PathBuf>,
    pub has_vault: bool,
    /// There is a way to give the password to `ssh-keygen`.
    pub can_protect: bool,
    /// The key goes by itself, with a permission from the browser.
    pub can_send: bool,
}
