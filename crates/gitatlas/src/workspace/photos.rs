//! Finds the photos of the authors, but only with the permission of the user.

use gitatlas_core::photos::Photos;
use gpui_kit::{AppContext as _, Context, Task};

use super::Workspace;
use crate::views::avatar::Avatars;

/// How many photos to look for at the same time.
const AT_ONCE: usize = 3;

impl Workspace {
    /// Starts or stops looking, as the settings say.
    pub(super) fn update_photos(&mut self, cx: &mut Context<Self>) {
        self.finding_photos = Vec::new();
        if !self.settings.author_photos {
            cx.set_global(Avatars::default());
            return cx.refresh_windows();
        }
        let (wanted, asked) = async_channel::unbounded::<String>();
        cx.set_global(Avatars::new(wanted));
        cx.refresh_windows();
        let photos = Photos::new(self.dirs.photos_folder());
        self.finding_photos =
            (0..AT_ONCE).map(|_| find(photos.clone(), asked.clone(), cx)).collect();
    }
}

fn find(
    photos: Photos,
    asked: async_channel::Receiver<String>,
    cx: &mut Context<Workspace>,
) -> Task<()> {
    cx.spawn(async move |_, cx| {
        while let Ok(email) = asked.recv().await {
            let photo = cx.background_spawn({
                let (photos, email) = (photos.clone(), email.clone());
                async move { photos.get(&email) }
            });
            // Without the network, the initial is enough. Nobody needs a warning for that.
            if let Ok(Some(photo)) = photo.await {
                cx.update(|cx| {
                    cx.global_mut::<Avatars>().add(email, photo);
                    cx.refresh_windows();
                });
            }
        }
    })
}
