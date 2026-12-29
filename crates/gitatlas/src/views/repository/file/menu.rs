//! What a right click offers on a line and on a revision.

use gpui_kit::{
    App, Context, WeakEntity,
    component::{
        Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
};

use super::{FileEvent, FileView, lines_name, version_of};
use crate::assets::AppIcon;

fn item(
    icon: AppIcon,
    label: impl Into<gpui_kit::SharedString>,
    this: &WeakEntity<FileView>,
    act: impl Fn(&mut FileView, &mut Context<FileView>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, _, cx| {
        this.update(cx, |this, cx| act(this, cx)).ok();
    })
}

/// What can be done with a commit, wherever it is.
fn of_commit(menu: PopupMenu, hash: &str, this: &WeakEntity<FileView>) -> PopupMenu {
    let (to, copied) = (hash.to_owned(), hash.to_owned());
    menu.separator()
        .item(item(AppIcon::Branch, "Mostrar no grafo", this, move |_, cx| {
            cx.emit(FileEvent::GoTo(to.clone()));
        }))
        .item(item(AppIcon::Copy, "Copiar hash", this, move |_, cx| {
            cx.emit(FileEvent::CopyHash(copied.clone()));
        }))
}

pub(super) fn of_lines(menu: PopupMenu, this: &WeakEntity<FileView>, cx: &App) -> PopupMenu {
    let Some(view) = this.upgrade() else { return menu };
    let view = view.read(cx);
    let (Some(lines), Some(commit)) = (view.picked_lines(), view.picked_commit()) else {
        return menu;
    };
    let name = lines_name(&lines);
    let of = if lines.start() == lines.end() { "da" } else { "das" };
    let label = format!("Histórico {of} {}", name.to_lowercase());
    let menu = menu.item(item(AppIcon::History, label, this, FileView::show_lines));
    let menu = match commit.before.clone().filter(|_| commit.hash.is_some()) {
        Some(before) => {
            menu.item(item(AppIcon::ArrowLeft, "Ver antes deste commit", this, move |this, cx| {
                this.show_version(before.clone(), cx);
            }))
        }
        None => menu,
    };
    match &commit.hash {
        Some(hash) => of_commit(menu, hash, this),
        None => menu,
    }
}

pub(super) fn of_revision(menu: PopupMenu, this: &WeakEntity<FileView>, cx: &App) -> PopupMenu {
    let Some(view) = this.upgrade() else { return menu };
    let Some(revision) = view.read(cx).revision() else { return menu };
    let version = version_of(revision);
    let menu = menu.item(item(AppIcon::Document, "Blame nesta revisão", this, move |this, cx| {
        this.show_version(version.clone(), cx);
    }));
    of_commit(menu, &revision.commit.hash, this)
}
