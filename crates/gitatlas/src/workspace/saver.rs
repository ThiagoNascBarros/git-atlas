//! Writes the app's own files away from the interface, one after the other.

use std::io;

use gpui_kit::{AppContext as _, Context, Task};

use super::Workspace;

impl Workspace {
    /// Runs `write` after the ones before it, so an older value never lands on top of a newer one.
    pub(super) fn save(
        &mut self,
        write: impl FnOnce() -> io::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let previous = std::mem::replace(&mut self.saving, Task::ready(()));
        let (done, result) = async_channel::bounded(1);
        self.saving = cx.background_spawn(async move {
            previous.await;
            done.send(write()).await.ok();
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = result.recv().await {
                this.update(cx, |this, cx| {
                    this.report(format!("Não foi possível guardar as preferências: {error}"), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Lets the last writes finish before the app closes.
    pub(super) fn finish_saving(&mut self) -> Task<()> {
        std::mem::replace(&mut self.saving, Task::ready(()))
    }
}
