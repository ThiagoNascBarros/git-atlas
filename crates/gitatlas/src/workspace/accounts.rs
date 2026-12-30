//! Connects the accounts of the user: goes through the steps on threads of their own, and tells the
//! screen how each one went.

use std::{cell::Cell, io, path::PathBuf, thread, time::Duration};

use async_channel::{Receiver, Sender};
use gitatlas_core::{
    accounts::{Account, AccountError, Authorizer, Computer, Key, Place, Polled, Token},
    vcs::git::{Cancel, Git, GitError, Network},
};
use gpui_kit::{
    AppContext as _, AsyncApp, ClipboardItem, Context, Entity, ParentElement as _, WeakEntity,
    Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{Workspace, questions::Asker, tabs::Content};
use crate::{
    theme::ui_px,
    views::{
        accounts::{
            AccountsEvent, AccountsView, Found,
            flow::{Flow, Plan, Step},
            forms::{DisconnectForm, DisconnectFormEvent, ServerForm, ServerFormEvent},
            of,
        },
        widgets::toast,
    },
};

/// The account that is being connected. Dropping it takes back what was not finished.
pub(super) struct Connecting {
    /// The user did their part.
    go: Sender<()>,
    cancel: Cancel,
}

impl Drop for Connecting {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Does it on a thread of its own, as it may wait for a server or for the user.
fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = async_channel::bounded(1);
    // Without a thread, who waits for the answer hears that there is none.
    let started = thread::Builder::new().name("accounts".into());
    started.spawn(move || sender.try_send(work()).ok()).ok();
    receiver
}

async fn wait<T>(work: Receiver<Result<T, AccountError>>) -> Result<T, AccountError> {
    let no_thread = || Err(GitError::from(io::Error::other("sem uma thread livre")).into());
    work.recv().await.unwrap_or_else(|_| no_thread())
}

impl Workspace {
    pub(super) fn read_accounts(&mut self, cx: &mut Context<Self>) {
        let (computer, store) = (self.computer.clone(), self.accounts.clone());
        let accounts = cx.background_spawn(async move { computer.accounts(&store) });
        cx.spawn(async move |this, cx| {
            let accounts = accounts.await;
            this.update(cx, |this, cx| this.show_accounts(accounts, cx)).ok();
        })
        .detach();
    }

    fn show_accounts(
        &mut self,
        accounts: Result<Vec<Account>, AccountError>,
        cx: &mut Context<Self>,
    ) {
        match (accounts, self.accounts_view(cx)) {
            (Ok(accounts), Some(view)) => {
                view.update(cx, |view, cx| view.set_accounts(accounts, cx));
            }
            (Err(error), _) => {
                self.report(format!("Não foi possível ler as contas: {error}"), cx);
            }
            _ => {}
        }
    }

    fn accounts_view(&self, cx: &Context<Self>) -> Option<Entity<AccountsView>> {
        Some(self.settings_view.as_ref()?.read(cx).accounts().clone())
    }

    pub(super) fn on_accounts(
        &mut self,
        view: &Entity<AccountsView>,
        event: &AccountsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.clone() {
            AccountsEvent::Add => self.ask_server(window, cx),
            AccountsEvent::Enter(place) => self.enter_account(place, false, window, cx),
            AccountsEvent::MakeKey(makes) => {
                view.update(cx, |view, cx| view.change_flow(|flow| flow.set_makes_key(makes), cx));
            }
            AccountsEvent::Begin(plan) => self.connect(view, plan, cx),
            AccountsEvent::GoOn => {
                if let Some(connecting) = &self.connecting {
                    connecting.go.try_send(()).ok();
                }
            }
            AccountsEvent::Leave => self.connecting = None,
            AccountsEvent::Copy(text, told) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                window.push_notification(toast(NotificationType::Success, told), cx);
            }
            AccountsEvent::Open(page) => cx.open_url(&page),
            AccountsEvent::Test(place) => self.test_account(view, place, cx),
            AccountsEvent::Disconnect(account) => self.ask_disconnect(account, window, cx),
        }
    }

    /// Shows the way to connect this one. With `swaps_https`, for who came from an address with
    /// `https://`.
    pub(super) fn enter_account(
        &mut self,
        place: Place,
        swaps_https: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        let Some(settings) = self.settings_view.clone() else { return };
        settings.update(cx, |settings, cx| settings.show_accounts(cx));
        let (computer, store) = (self.computer.clone(), self.accounts.clone());
        let can_protect = self.asker.can_ask();
        let found = cx.background_spawn({
            let place = place.clone();
            async move {
                let accounts = computer.accounts(&store).unwrap_or_default();
                // Neither the one being changed nor the one made for another account.
                let is_other = |key: &PathBuf| {
                    let is_same = |it: &Account| it.place.host == place.host;
                    let uses = |it: &Account| it.key == *key;
                    !accounts.iter().any(|it| uses(it) && (is_same(it) || computer.is_own(key)))
                };
                let found = Found {
                    new_key: computer.new_key(&place),
                    key: computer.keys(&place).into_iter().find(is_other),
                    has_vault: computer.vault.is_there(),
                    can_protect,
                    can_send: computer.authorizer(&place).is_some(),
                };
                let old = accounts.into_iter().find(|it| it.place.host == place.host);
                (found, old)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (found, old) = found.await;
            this.update_in(cx, |this, window, cx| {
                let Some(view) = this.accounts_view(cx) else { return };
                view.update(cx, |view, cx| {
                    let flow = Flow::new(place, found, old, swaps_https, window, cx);
                    view.show_flow(Some(flow), cx);
                });
            })
            .ok();
        })
        .detach();
    }

    fn ask_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.accounts.clone();
        let taken = cx.background_spawn(async move { store.list().unwrap_or_default() });
        cx.spawn_in(window, async move |this, cx| {
            let taken = taken.await.into_iter().map(|account| account.place.host).collect();
            this.update_in(cx, |_, window, cx| Self::open_server_form(taken, window, cx)).ok();
        })
        .detach();
    }

    fn open_server_form(taken: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ServerForm::new(taken, window, cx));
        cx.subscribe_in(&form, window, |this, _, event, window, cx| {
            window.close_dialog(cx);
            if let ServerFormEvent::Enter(place) = event.clone() {
                this.enter_account(place, false, window, cx);
            }
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let title = "Outra conta ou servidor próprio";
            dialog.w(ui_px(480., cx)).title(title).child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    fn connect(&mut self, view: &Entity<AccountsView>, plan: Plan, cx: &mut Context<Self>) {
        let (go, went) = async_channel::unbounded();
        let cancel = Cancel::default();
        self.connecting = Some(Connecting { go, cancel: cancel.clone() });
        let connection = Connection {
            authorizer: self.computer.authorizer(&plan.place).cloned(),
            computer: self.computer.clone(),
            git: self.git.clone(),
            asker: self.asker.clone(),
            home: self.dirs.home.clone(),
            store: self.accounts.clone(),
            plan,
            view: view.downgrade(),
            went,
            cancel,
        };
        let (view, host) = (view.downgrade(), connection.plan.place.host.clone());
        cx.spawn(async move |this, cx| {
            let connected = connection.run(cx).await;
            this.update(cx, |this, cx| match connected {
                Ok(Some(accounts)) => {
                    this.show_accounts(Ok(accounts), cx);
                    this.trust_servers_again(cx);
                    // It has just got in with this key.
                    view.update(cx, |view, cx| view.answered(&host, None, cx)).ok();
                }
                Ok(None) => {}
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    /// The servers that refused the automatic fetch may take the key.
    fn trust_servers_again(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let Content::Ready(session) = &tab.content {
                session.update(cx, |it, cx| it.trust_server_again(cx));
            }
        }
    }

    fn test_account(&mut self, view: &Entity<AccountsView>, place: Place, cx: &mut Context<Self>) {
        let (computer, host) = (self.computer.clone(), place.host.clone());
        let network = network(&self.asker, &self.dirs.home, &place, &Cancel::default());
        let tested = apart(move || computer.test(&place, &network));
        let view = view.downgrade();
        cx.spawn(async move |_, cx| {
            let problem = wait(tested).await.err().map(|it| it.to_string());
            view.update(cx, |view, cx| view.answered(&host, problem, cx)).ok();
        })
        .detach();
    }

    fn ask_disconnect(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        let (store, computer) = (self.accounts.clone(), self.computer.clone());
        let is_shared = cx.background_spawn({
            let account = account.clone();
            async move {
                let others = store.list().unwrap_or_default();
                others.iter().any(|it| it.place != account.place && it.key == account.key)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let can_delete = !is_shared.await && computer.is_own(&account.key);
            this.update_in(cx, |_, window, cx| {
                let key = computer.short(&account.key);
                let form = cx.new(|_| DisconnectForm::new(&account, key, can_delete));
                cx.subscribe_in(&form, window, move |this, _, event, window, cx| {
                    window.close_dialog(cx);
                    if let DisconnectFormEvent::Disconnect(deletes) = *event {
                        this.disconnect(account.clone(), deletes, cx);
                    }
                })
                .detach();
                window.open_dialog(cx, move |dialog, _, cx| {
                    dialog
                        .w(ui_px(480., cx))
                        .title(form.read(cx).title())
                        .child(form.clone())
                        .on_ok(|_, _, _| false)
                });
            })
            .ok();
        })
        .detach();
    }

    fn disconnect(&mut self, account: Account, deletes_key: bool, cx: &mut Context<Self>) {
        let (computer, git) = (self.computer.clone(), self.git.clone());
        let store = self.accounts.clone();
        let done = apart(move || {
            if account.swaps_https {
                computer.swap_https(&git, &account.place, false)?;
            }
            computer.forget(&account.place)?;
            if deletes_key {
                computer.delete_key(&account.key)?;
            }
            store.remove(&account.place.host).map_err(GitError::Io)?;
            computer.accounts(&store)
        });
        cx.spawn(async move |this, cx| {
            let done = wait(done).await;
            this.update(cx, |this, cx| match done {
                Ok(accounts) => this.show_accounts(Ok(accounts), cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }
}

/// To get in the server of this account.
fn network(asker: &Asker, home: &std::path::Path, place: &Place, cancel: &Cancel) -> Network {
    let mut network = Network::new(cancel.clone(), |_| {});
    let purpose = format!("Para testar a conta {}.", of(place));
    network.askpass = asker.askpass(purpose, home.to_owned(), cancel.clone());
    network
}

/// Everything the steps need.
struct Connection {
    computer: Computer,
    git: Git,
    asker: Asker,
    home: PathBuf,
    store: gitatlas_core::accounts::AccountStore,
    /// `None` when the user has to paste the key.
    authorizer: Option<Authorizer>,
    plan: Plan,
    view: WeakEntity<AccountsView>,
    went: Receiver<()>,
    cancel: Cancel,
}

/// What the steps leave for the next ones.
#[derive(Default)]
struct Made {
    token: Option<Token>,
    key: Option<Key>,
    /// Who the server says it is.
    person: Option<String>,
    is_configured: bool,
    accounts: Vec<Account>,
}

impl Connection {
    /// Goes through the steps, waiting for the user after each one that fails. Returns the accounts
    /// there are now, or nothing if the user left.
    async fn run(self, cx: &mut AsyncApp) -> Result<Option<Vec<Account>>, AccountError> {
        let steps = [Step::Authorize, Step::Key, Step::Send, Step::Test, Step::Configure];
        let mut made = Made::default();
        let mut at = usize::from(self.authorizer.is_none());
        while let Some(&step) = steps.get(at) {
            if self.went.is_closed() {
                return self.leave(made).await;
            }
            self.show(cx, |flow| flow.run(step));
            match self.take(step, &mut made, cx).await {
                Ok(()) => at += 1,
                Err(AccountError::Git(GitError::Cancelled)) => return self.leave(made).await,
                Err(error) => {
                    self.show(cx, |flow| flow.failed(step, error.to_string()));
                    if self.went.recv().await.is_err() {
                        return self.leave(made).await;
                    }
                    // The permission may be what was refused.
                    if step == Step::Send && self.authorizer.is_some() {
                        at = 0;
                    }
                }
            }
        }
        self.show(cx, Flow::done);
        Ok(Some(made.accounts))
    }

    fn show(&self, cx: &mut AsyncApp, change: impl FnOnce(&mut Flow)) {
        // The screen may be gone.
        self.view.update(cx, |view, cx| view.change_flow(change, cx)).ok();
    }

    async fn take(
        &self,
        step: Step,
        made: &mut Made,
        cx: &mut AsyncApp,
    ) -> Result<(), AccountError> {
        let computer = self.computer.clone();
        let place = self.plan.place.clone();
        match step {
            Step::Authorize => {
                if let Some(authorizer) = &self.authorizer {
                    made.token = Some(self.authorize(authorizer, cx).await?);
                }
            }
            // It worked before: another one would only be left there.
            Step::Key if made.key.is_some() => {}
            Step::Key => made.key = Some(self.make_key().await?),
            Step::Send => {
                let public = made.key.as_ref().map(|key| key.public.clone()).unwrap_or_default();
                match (self.authorizer.clone(), made.token.take()) {
                    (Some(authorizer), Some(token)) => {
                        wait(apart(move || authorizer.send_key(&token, &public))).await?;
                    }
                    _ => {
                        self.show(cx, |flow| flow.ask_paste(public));
                        self.went.recv().await.map_err(|_| GitError::Cancelled)?;
                    }
                }
            }
            Step::Test => {
                let Some(key) = made.key.as_ref().map(|key| key.path.clone()) else {
                    return Ok(());
                };
                let network = network(&self.asker, &self.home, &place, &self.cancel);
                let tried = apart(move || computer.try_key(&place, &key, &network));
                made.person = wait(tried).await?;
            }
            // Never before the key got in: the app may be closed at any time.
            Step::Configure => {
                let Some(key) = made.key.as_ref().map(|key| key.path.clone()) else {
                    return Ok(());
                };
                made.is_configured = true;
                wait(apart(move || computer.configure(&place, &key))).await?;
                made.accounts = self.keep(made.key.as_ref(), made.person.clone()).await?;
            }
        }
        Ok(())
    }

    async fn authorize(
        &self,
        authorizer: &Authorizer,
        cx: &mut AsyncApp,
    ) -> Result<Token, AccountError> {
        let asked = authorizer.clone();
        let code = wait(apart(move || asked.start())).await?;
        self.show(cx, |flow| flow.ask_code(code.clone()));
        let mut seconds = code.interval;
        loop {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            if self.went.is_closed() {
                return Err(GitError::Cancelled.into());
            }
            let (asked, code) = (authorizer.clone(), code.clone());
            match wait(apart(move || asked.poll(&code))).await? {
                Polled::Waiting(more) => seconds = more,
                Polled::Allowed(token) => return Ok(token),
            }
        }
    }

    async fn make_key(&self) -> Result<Key, AccountError> {
        let computer = self.computer.clone();
        let (place, chosen) = (self.plan.place.clone(), self.plan.key.clone());
        let password = self.plan.password.clone().zip(self.asker.program());
        let network = Network::new(self.cancel.clone(), |_| {});
        wait(apart(move || {
            if let Some(key) = chosen {
                return computer.key(&key);
            }
            let kept = password.as_ref().map(|(password, _)| password.clone());
            let key = computer.create_key(&place, password, network)?;
            if let Some(password) = kept {
                // Without a vault, SSH asks for it.
                computer.vault.keep(&key.path, &password).ok();
            }
            Ok(key)
        }))
        .await
    }

    /// Remembers the account that worked.
    async fn keep(
        &self,
        key: Option<&Key>,
        person: Option<String>,
    ) -> Result<Vec<Account>, AccountError> {
        let account = Account {
            place: self.plan.place.clone(),
            key: key.map(|key| key.path.clone()).unwrap_or_default(),
            person,
            swaps_https: self.plan.swaps_https,
        };
        let (computer, git, store) = (self.computer.clone(), self.git.clone(), self.store.clone());
        wait(apart(move || {
            computer.swap_https(&git, &account.place, account.swaps_https)?;
            store.put(account).map_err(GitError::from)?;
            computer.accounts(&store)
        }))
        .await
    }

    /// Goes back to the key there was, if there was one.
    async fn leave(self, made: Made) -> Result<Option<Vec<Account>>, AccountError> {
        if made.is_configured {
            let Self { computer, store, plan, .. } = self;
            wait(apart(move || {
                let accounts = store.list().map_err(GitError::from)?;
                match accounts.iter().find(|it| it.place.host == plan.place.host) {
                    Some(old) => computer.configure(&old.place, &old.key),
                    None => computer.forget(&plan.place),
                }
            }))
            .await?;
        }
        Ok(None)
    }
}
