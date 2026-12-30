//! Opening files in the other programs of the user.

use std::thread;

use gitatlas_core::{
    tools::{Errand, Tool, ToolSettings, Toolbox},
    vcs::git::Changed,
};
use gpui_kit::{AppContext as _, Context};

use super::{RepositorySession, SessionEvent, conflicts::name, report};

impl RepositorySession {
    /// Finds the programs of the user, that the menus offer.
    pub fn read_tools(&mut self, settings: ToolSettings, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let tools = cx.background_spawn(async move { Toolbox::of(&repository, &settings) });
        self.reading_tools = cx.spawn(async move |this, cx| {
            let tools = tools.await;
            this.update(cx, |this, cx| {
                this.view.update(cx, |it, cx| it.set_tools(&tools, cx));
                this.tools = tools;
            })
            .ok();
        });
    }

    /// Nothing happens without a program or without what to open, as when the menu is of a moment
    /// ago.
    pub(super) fn open_in(
        &mut self,
        tool: Option<Tool>,
        errand: Option<Errand>,
        cx: &mut Context<Self>,
    ) {
        let (Some(tool), Some(errand)) = (tool, errand) else { return };
        let (place, file) = (tool.place(), name(errand.path()));
        // Another program takes a moment to show its window.
        cx.emit(SessionEvent::Told(format!("Abrindo {file} {place}…").into()));
        let is_merge = matches!(errand, Errand::Merge(_));
        let repository = self.repository.clone();
        let (sender, receiver) = async_channel::bounded(1);
        // It is there for as long as someone works in it, and the background threads are few.
        thread::spawn(move || sender.send_blocking(tool.open(&repository, &errand)));
        cx.spawn(async move |this, cx| {
            let Ok(closed) = receiver.recv().await else { return };
            this.update(cx, |this, cx| {
                match closed {
                    Err(error) => report(&error, cx),
                    Ok(true) if is_merge => {
                        let from = place.replacen("na ", "da ", 1).replacen("no ", "do ", 1);
                        let text =
                            format!("{file} voltou {from}. Confira e marque como resolvido.");
                        cx.emit(SessionEvent::Told(text.into()));
                    }
                    Ok(_) => {}
                }
                // The watcher would also tell, but later.
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }
}
