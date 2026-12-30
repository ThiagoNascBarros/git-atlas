//! What a right click on a file offers.

use std::{collections::BTreeSet, path::Path};

use gitatlas_core::vcs::{
    engine::{IGNORE_FILE, Ignore},
    git::{Change, ChangeKind, MergeSide},
};
use gpui_kit::{
    WeakEntity,
    component::{
        Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
};

use super::{FileTab, FilesEvent, FilesView, SectionKind, file_name};
use crate::assets::AppIcon;

/// The items for these files, that are all of the same section.
pub(super) fn items(files: &[Change]) -> Vec<(String, FilesEvent)> {
    let is_new = |change: &Change| change.kind == ChangeKind::Untracked;
    // To hide the list of what is hidden is never what someone wants.
    if files.iter().any(|it| it.path == Path::new(IGNORE_FILE)) {
        return Vec::new();
    }
    // One that is gone is already out, and a conflict needs an answer first.
    let is_tracked =
        |change: &Change| !matches!(change.kind, ChangeKind::Deleted | ChangeKind::Conflicted);
    let mut items = Vec::new();
    if let Some(first) = files.first().filter(|it| it.kind == ChangeKind::Conflicted) {
        items.push(("Resolver conflitos".to_owned(), FilesEvent::Resolve(first.path.clone())));
        for (name, side) in [("Atual", MergeSide::Current), ("Entrada", MergeSide::Incoming)] {
            let label = format!("Ficar com {name}");
            items.push((label, FilesEvent::TakeSide(files.to_vec(), side)));
        }
        return items;
    }
    if !files.is_empty() && files.iter().all(is_new) {
        let what = files.iter().map(|it| Ignore::File(it.path.clone())).collect();
        items.push((format!("Ignorar {}", names(files)), FilesEvent::Ignore(what)));
        let extensions: BTreeSet<_> = files.iter().map(|it| it.path.extension()).collect();
        if let (1, Some(Some(extension))) = (extensions.len(), extensions.first())
            && let Some(extension) = extension.to_str()
        {
            let what = vec![Ignore::Extension(extension.to_owned())];
            items.push((format!("Ignorar arquivos .{extension}"), FilesEvent::Ignore(what)));
        }
        if let [file] = files
            && let Some(folder) = file.path.parent().filter(|it| *it != Path::new(""))
        {
            let what = vec![Ignore::Folder(folder.to_path_buf())];
            let label = format!("Ignorar a pasta {}", folder.display());
            items.push((label, FilesEvent::Ignore(what)));
        }
    } else if !files.is_empty() && !files.iter().any(is_new) && files.iter().all(is_tracked) {
        let label = format!("Parar de rastrear {}", names(files));
        items.push((label, FilesEvent::Untrack(files.to_vec())));
    }
    items
}

fn names(files: &[Change]) -> String {
    match files {
        [file] => file_name(&file.path),
        files => format!("{} arquivos", files.len()),
    }
}

/// What there is to see of a file. One that Git does not know has nothing to tell.
pub(super) fn look(
    menu: PopupMenu,
    kind: SectionKind,
    change: &Change,
    this: &WeakEntity<FilesView>,
) -> PopupMenu {
    if change.kind == ChangeKind::Untracked {
        return menu;
    }
    let item = |icon, label: &'static str, tab| {
        let (this, change) = (this.clone(), change.clone());
        PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, _, cx| {
            let event = FilesEvent::Look(tab, kind, change.clone());
            this.update(cx, |_, cx| cx.emit(event)).ok();
        })
    };
    let menu = menu.item(item(AppIcon::History, "Histórico do arquivo", FileTab::History));
    menu.item(item(AppIcon::Person, "Blame do arquivo", FileTab::Blame)).separator()
}

pub(super) fn build(menu: PopupMenu, files: &[Change], this: &WeakEntity<FilesView>) -> PopupMenu {
    let mut items = items(files);
    let has_more = !items.is_empty();
    items.push((format!("Editar o {IGNORE_FILE}"), FilesEvent::EditIgnore));
    let last = items.len() - 1;
    items.into_iter().enumerate().fold(menu, |menu, (at, (label, event))| {
        let this = this.clone();
        let menu = if has_more && at == last { menu.separator() } else { menu };
        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
            this.update(cx, |_, cx| cx.emit(event.clone())).ok();
        }))
    })
}
