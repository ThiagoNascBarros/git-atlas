//! The circle that tells who made a commit: a photo, if the user allowed them, or an initial.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    App, Global, IntoElement, ParentElement as _, Styled as _, StyledImage as _, div, img,
};

use crate::theme::{colors, lane_color, ui};

/// The photos already known, for the whole app. The workspace finds the ones it asks for.
#[derive(Default)]
pub struct Avatars {
    photos: HashMap<String, Arc<Path>>,
    asked: RefCell<HashSet<String>>,
    /// Without it, nobody gave permission.
    wanted: Option<async_channel::Sender<String>>,
}

impl Global for Avatars {}

impl Avatars {
    /// Whoever listens finds the photo of each email.
    pub fn new(wanted: async_channel::Sender<String>) -> Self {
        Self { wanted: Some(wanted), ..Self::default() }
    }

    pub fn add(&mut self, email: String, photo: PathBuf) {
        self.photos.insert(email, photo.into());
    }

    /// Asks for the photo the first time.
    pub fn photo(&self, email: &str) -> Option<Arc<Path>> {
        let wanted = self.wanted.as_ref()?;
        let photo = self.photos.get(email).cloned();
        if photo.is_none() && self.asked.borrow_mut().insert(email.to_owned()) {
            wanted.try_send(email.to_owned()).ok();
        }
        photo
    }
}

/// The first letter of the name.
pub fn initial(name: &str) -> String {
    let first = name.chars().find(|it| it.is_alphanumeric());
    first.map_or("?".to_owned(), |first| first.to_uppercase().collect())
}

/// The same person has the same color everywhere, in every repository.
fn color(email: &str) -> usize {
    email.bytes().fold(0, |sum, byte| (sum * 31 + usize::from(byte)) % 9973)
}

/// The name is always beside it, so it says nothing to who does not see it.
pub fn avatar(name: &str, email: &str, size: f32, cx: &App) -> impl IntoElement + use<> {
    let photo = cx.try_global::<Avatars>().and_then(|avatars| avatars.photo(email));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(ui(size))
        .rounded_full()
        .bg(lane_color(color(&email.to_lowercase()), cx))
        .text_color(colors(cx).on_fill)
        .text_size(ui(size / 2.))
        .line_height(ui(size))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        // It stays under the photo, for while it is not ready.
        .child(initial(name))
        .children(photo.map(|photo| {
            img(photo)
                .absolute()
                .inset_0()
                .size_full()
                .rounded_full()
                .object_fit(gpui_kit::ObjectFit::Cover)
        }))
}
