//! What the window tells over everything else.

use gpui_kit::{
    SharedString, WeakEntity,
    component::{
        Sizable as _,
        button::Button,
        notification::{Notification, NotificationType},
    },
};

use super::session::RepositorySession;
use crate::views::widgets::toast;

/// A message over the window.
pub enum Notice {
    Problem(SharedString),
    /// Something small that worked, with nothing to take back.
    Told(SharedString),
    /// Something that was done, with a button to take it back.
    Done {
        text: SharedString,
        entry: u64,
        session: WeakEntity<RepositorySession>,
    },
}

impl Notice {
    pub fn toast(self) -> Notification {
        match self {
            Self::Problem(text) => toast(NotificationType::Error, text).autohide(false),
            Self::Told(text) => toast(NotificationType::Success, text).autohide(true),
            Self::Done { text, entry, session } => toast(NotificationType::Success, text)
                .action(move |_, _, cx| {
                    let session = session.clone();
                    Button::new("undo-entry")
                        .small()
                        .label("Desfazer")
                        .accessibility_label("Desfazer isto")
                        .on_click(cx.listener(move |notification, _, window, cx| {
                            session.update(cx, |it, cx| it.undo_entry(entry, cx)).ok();
                            notification.dismiss(window, cx);
                        }))
                })
                .autohide(true),
        }
    }
}
