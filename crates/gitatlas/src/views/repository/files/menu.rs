//! What a right click on a file offers.

use std::{collections::BTreeSet, path::Path};

use gitatlas_core::{
    tools::Toolbox,
    vcs::{
        engine::{IGNORE_FILE, Ignore},
        git::{Change, ChangeKind, MergeSide},
    },
};
use gpui_kit::{
    WeakEntity,
    component::menu::{PopupMenu, PopupMenuItem},
};

use super::{FileTab, FilesEvent, FilesView, SectionKind, file_name};
use crate::assets::AppIcon;

pub(super) struct Item {
    icon: Option<AppIcon>,
    label: String,
    event: FilesEvent,
}

fn item(icon: AppIcon, label: impl Into<String>, event: FilesEvent) -> Item {
    Item { icon: Some(icon), label: label.into(), event }
}

/// The groups of items for these files, that are all of the same section.
pub(super) fn items(
    kind: SectionKind,
    files: &[Change],
    tools: &Toolbox,
    can_write: bool,
) -> Vec<Vec<Item>> {
    let is_conflicted = kind == SectionKind::Conflicts;
    let mut first = Vec::new();
    if let (true, true, Some(file)) = (is_conflicted, can_write, files.first()) {
        let event = FilesEvent::Resolve(file.path.clone());
        first.push(item(AppIcon::Merge, "Resolver conflitos", event));
    }
    // Each file opens a window: one at a time.
    if let [file] = files {
        first.extend(outside(kind, file, tools, can_write));
    }
    let mut groups = vec![first, look(kind, files)];
    if can_write && is_conflicted {
        let take = |side| FilesEvent::TakeSide(files.to_vec(), side);
        groups.push(vec![
            item(AppIcon::Desktop, "Ficar com Atual", take(MergeSide::Current)),
            item(AppIcon::ArrowNext, "Ficar com Entrada", take(MergeSide::Incoming)),
        ]);
    }
    if can_write && kind.is_local() {
        if !is_conflicted {
            groups.push(ignoring(files));
        }
        let label = format!("Editar o {IGNORE_FILE}");
        groups.push(vec![item(AppIcon::DocumentSettings, label, FilesEvent::EditIgnore)]);
    }
    groups.retain(|group| !group.is_empty());
    groups
}

/// What there is to see of a file. One that Git does not know has nothing to tell.
fn look(kind: SectionKind, files: &[Change]) -> Vec<Item> {
    let [file] = files else { return Vec::new() };
    if file.kind == ChangeKind::Untracked {
        return Vec::new();
    }
    let look = |icon, label, tab| item(icon, label, FilesEvent::Look(tab, kind, file.clone()));
    vec![
        look(AppIcon::History, "Histórico do arquivo", FileTab::History),
        look(AppIcon::Person, "Blame do arquivo", FileTab::Blame),
    ]
}

/// The other programs of the user.
fn outside(kind: SectionKind, file: &Change, tools: &Toolbox, can_write: bool) -> Vec<Item> {
    // Another repository, inside this one.
    if file.path.as_os_str().to_string_lossy().ends_with('/') {
        return Vec::new();
    }
    let mut items = Vec::new();
    let is_new = matches!(file.kind, ChangeKind::Added | ChangeKind::Untracked);
    if kind == SectionKind::Conflicts {
        if let Some(tool) = tools.merge.as_ref().filter(|_| can_write) {
            let event = FilesEvent::Merge(file.path.clone());
            items.push(item(AppIcon::WindowNew, format!("Abrir {}", tool.place()), event));
        }
        return items;
    }
    if let Some(tool) = tools.compare.as_ref().filter(|_| !is_new) {
        let event = FilesEvent::Compare(kind, file.clone());
        items.push(item(AppIcon::WindowNew, format!("Comparar {}", tool.place()), event));
    }
    if let Some(tool) = tools.editor.as_ref().filter(|_| file.kind != ChangeKind::Deleted) {
        let event = FilesEvent::Edit(file.path.clone());
        items.push(item(AppIcon::Edit, format!("Abrir {}", tool.place()), event));
    }
    items
}

fn ignoring(files: &[Change]) -> Vec<Item> {
    let is_new = |change: &Change| change.kind == ChangeKind::Untracked;
    let mut items = Vec::new();
    // To hide the list of what is hidden is never what someone wants.
    if files.is_empty() || files.iter().any(|it| it.path == Path::new(IGNORE_FILE)) {
        return items;
    }
    let mut add = |label: String, event| items.push(Item { icon: None, label, event });
    if files.iter().all(is_new) {
        let what = files.iter().map(|it| Ignore::File(it.path.clone())).collect();
        add(format!("Ignorar {}", names(files)), FilesEvent::Ignore(what));
        let extensions: BTreeSet<_> = files.iter().map(|it| it.path.extension()).collect();
        if let (1, Some(Some(extension))) = (extensions.len(), extensions.first())
            && let Some(extension) = extension.to_str()
        {
            let what = vec![Ignore::Extension(extension.to_owned())];
            add(format!("Ignorar arquivos .{extension}"), FilesEvent::Ignore(what));
        }
        if let [file] = files
            && let Some(folder) = file.path.parent().filter(|it| *it != Path::new(""))
        {
            let what = vec![Ignore::Folder(folder.to_path_buf())];
            add(format!("Ignorar a pasta {}", folder.display()), FilesEvent::Ignore(what));
        }
    } else if !files.iter().any(|it| is_new(it) || it.kind == ChangeKind::Deleted) {
        // One that is gone is already out.
        add(format!("Parar de rastrear {}", names(files)), FilesEvent::Untrack(files.to_vec()));
    }
    items
}

fn names(files: &[Change]) -> String {
    match files {
        [file] => file_name(&file.path),
        files => format!("{} arquivos", files.len()),
    }
}

pub(super) fn build(
    menu: PopupMenu,
    groups: Vec<Vec<Item>>,
    this: &WeakEntity<FilesView>,
) -> PopupMenu {
    groups.into_iter().enumerate().fold(menu, |menu, (at, group)| {
        let menu = if at > 0 { menu.separator() } else { menu };
        group.into_iter().fold(menu, |menu, Item { icon, label, event }| {
            let (this, row) = (this.clone(), PopupMenuItem::new(label));
            let row = match icon {
                Some(icon) => row.icon(icon),
                None => row,
            };
            menu.item(row.on_click(move |_, _, cx| {
                this.update(cx, |_, cx| cx.emit(event.clone())).ok();
            }))
        })
    })
}
