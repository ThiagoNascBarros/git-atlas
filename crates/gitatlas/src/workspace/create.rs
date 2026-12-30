//! Repositories that are not on this computer yet: cloning one and making a new one.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
};

use gitatlas_core::vcs::git::{Cancel, GitError, Network, NewRepository, Progress};
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, PathPromptOptions, Window,
    component::{WindowExt as _, dialog::DialogId},
};

use super::Workspace;
use crate::{
    theme::ui_px,
    views::{
        clone_form::{CloneForm, CloneFormEvent},
        create_form::{CreateForm, CreateFormEvent},
    },
};

enum Message {
    Progress(Progress),
    Ended(Result<(), GitError>),
}

impl Workspace {
    /// Where the last repository was opened from, as the next one tends to go there too.
    fn projects(&self, cx: &Context<Self>) -> PathBuf {
        let recent = self.start.read(cx).entries().first();
        let parent = recent.and_then(|entry| entry.path.parent()).map(Path::to_path_buf);
        parent.unwrap_or_else(|| self.dirs.home.join("Projetos"))
    }

    pub(super) fn ask_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (home, parent) = (self.dirs.home.clone(), self.projects(cx));
        let form = cx.new(|cx| CloneForm::new(home, parent, window, cx));
        let dialog = Rc::new(Cell::new(None::<DialogId>));
        let place = dialog.clone();
        cx.subscribe_in(&form, window, move |this, form, event, window, cx| match event.clone() {
            CloneFormEvent::Browse => {
                let form = form.clone();
                let then = move |_: &mut Self,
                                 folder: &Path,
                                 window: &mut Window,
                                 cx: &mut Context<Self>| {
                    form.update(cx, |form, cx| form.set_parent(folder, window, cx));
                };
                this.pick_folder("Escolher", then, window, cx);
            }
            CloneFormEvent::Clone { address, folder, is_recent } => {
                this.clone_repository(form, address, folder, is_recent, place.clone(), window, cx);
            }
            CloneFormEvent::Cancel => match &this.cloning {
                Some(cancel) => cancel.cancel(),
                None => close(&place, window, cx),
            },
        })
        .detach();
        let is_first = Cell::new(true);
        dialog.set(Some(window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let leaves = form.clone();
            dialog
                .w(ui_px(560., cx))
                .title("Clonar repositório")
                .child(form.clone())
                .overlay_closable(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    leaves.update(cx, |_, cx| cx.emit(CloneFormEvent::Cancel));
                    false
                })
        })));
    }

    #[expect(clippy::too_many_arguments, reason = "all of it comes from the form")]
    fn clone_repository(
        &mut self,
        form: &Entity<CloneForm>,
        address: String,
        folder: PathBuf,
        is_recent: bool,
        dialog: Rc<Cell<Option<DialogId>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancel = Cancel::default();
        let (sender, receiver) = async_channel::unbounded();
        let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
        let purpose = format!("Para clonar {name}.");
        // The settings of the user are what matters: there is no repository yet.
        let askpass = self.asker.askpass(purpose, self.dirs.home.clone(), cancel.clone());
        let started = thread::Builder::new().name("network".into()).spawn({
            let (git, folder, cancel) = (self.git.clone(), folder.clone(), cancel.clone());
            move || {
                let tell = sender.clone();
                let mut network = Network::new(cancel, move |progress| {
                    tell.try_send(Message::Progress(progress)).ok();
                });
                network.askpass = askpass;
                let result = git.clone_repository(&network, &address, &folder, is_recent);
                sender.try_send(Message::Ended(result)).ok();
            }
        });
        if let Err(error) = started {
            let problem = GitError::from(error).to_string();
            return form.update(cx, |form, cx| form.stopped(Some(problem), cx));
        }
        self.cloning = Some(cancel);
        let form = form.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut result = Err(GitError::Cancelled);
            while let Ok(mut message) = receiver.recv().await {
                // Only the last one is worth drawing.
                while let (Message::Progress(_), Ok(next)) = (&message, receiver.try_recv()) {
                    message = next;
                }
                match message {
                    Message::Progress(progress) => {
                        form.update(cx, |form, cx| form.advance(progress, cx));
                    }
                    Message::Ended(ended) => result = ended,
                }
            }
            this.update_in(cx, |this, window, cx| {
                this.cloning = None;
                let problem = match result {
                    Ok(()) => {
                        close(&dialog, window, cx);
                        return this.open(folder, window, cx);
                    }
                    Err(error @ GitError::FilesMissing(_)) => {
                        close(&dialog, window, cx);
                        this.report(error.to_string(), cx);
                        return this.open(folder, window, cx);
                    }
                    Err(GitError::Cancelled) => None,
                    Err(error) => Some(error.to_string()),
                };
                form.update(cx, |form, cx| form.stopped(problem, cx));
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ask_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (git, home) = (self.git.clone(), self.dirs.home.clone());
        let branch = cx.background_spawn(async move { git.first_branch(&home) });
        cx.spawn_in(window, async move |this, cx| {
            let branch = branch.await;
            this.update_in(cx, |this, window, cx| this.open_create(branch, window, cx)).ok();
        })
        .detach();
    }

    fn open_create(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        let (home, parent) = (self.dirs.home.clone(), self.projects(cx));
        let form = cx.new(|cx| CreateForm::new(home, &parent, branch, window, cx));
        cx.subscribe_in(&form, window, |this, form, event, window, cx| match event.clone() {
            CreateFormEvent::Browse => {
                let form = form.clone();
                let then = move |_: &mut Self,
                                 folder: &Path,
                                 window: &mut Window,
                                 cx: &mut Context<Self>| {
                    form.update(cx, |form, cx| form.set_parent(folder, window, cx));
                };
                this.pick_folder("Escolher", then, window, cx);
            }
            CreateFormEvent::Create(new) => this.create_repository(form.clone(), new, window, cx),
            CreateFormEvent::Close => window.close_dialog(cx),
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let title = "Criar repositório";
            dialog.w(ui_px(560., cx)).title(title).child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    fn create_repository(
        &mut self,
        form: Entity<CreateForm>,
        new: NewRepository,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (git, folder) = (self.git.clone(), new.folder.clone());
        let created = cx.background_spawn(async move { git.create_repository(&new) });
        cx.spawn_in(window, async move |this, cx| {
            let created = created.await;
            this.update_in(cx, |this, window, cx| match created {
                Ok(()) => {
                    window.close_dialog(cx);
                    this.open(folder, window, cx);
                }
                Err(error) => form.update(cx, |form, cx| form.failed(error.to_string(), cx)),
            })
            .ok();
        })
        .detach();
    }

    /// Asks the system for a folder.
    pub(super) fn pick_folder(
        &mut self,
        prompt: &'static str,
        then: impl FnOnce(&mut Self, &Path, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = paths.await;
            this.update_in(cx, |this, window, cx| match paths {
                Ok(Ok(paths)) => {
                    if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                        then(this, &path, window, cx);
                    }
                }
                Ok(Err(error)) => {
                    this.report(format!("Não foi possível escolher uma pasta: {error}"), cx);
                }
                Err(_) => {}
            })
            .ok();
        })
        .detach();
    }
}

fn close(dialog: &Cell<Option<DialogId>>, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(dialog) = dialog.take() {
        window.close_dialog_by_id(dialog, cx);
    }
}
