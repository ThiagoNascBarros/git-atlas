//! What each menu has.

use gitatlas_core::{
    config::GraphChange,
    vcs::{
        engine::{Joining, MergeWay, Place, Reset},
        git::{Mark, MergePreview, References},
    },
};

use super::{
    Around, BisectStep, Does, Item, Origin, Request, Shortcut, Target, copy, item, item_that,
};
use crate::{
    assets::AppIcon,
    views::repository::{StashAction, seen::Seen},
};

/// What the graph can have more or less of. It changes nothing in the repository.
pub(super) fn graph_items(target: &Target, seen: &Seen) -> Vec<Item> {
    let Some(name) = target.reference() else { return Vec::new() };
    let item = |icon, label: &str, change: fn(String) -> GraphChange, shortcut| {
        item(icon, label, Request::Graph(change(name.clone()))).on(shortcut)
    };
    let filter = &seen.filter;
    let is_group = matches!(target, Target::Group(_) | Target::Server(_));
    let mut items = Vec::new();
    if !is_group {
        let is_there = filter.only.contains(&name);
        let has_others = filter.only.len() > usize::from(is_there);
        if !is_there || has_others {
            let label = "Ver só esta no grafo";
            items.push(item(AppIcon::Filter, label, GraphChange::Only, Shortcut::Isolate));
        }
        items.extend(match (is_there, has_others) {
            (true, true) => {
                let label = "Tirar esta do grafo";
                Some(item(AppIcon::Subtract, label, GraphChange::Leave, Shortcut::Together))
            }
            (true, false) => {
                let label = "Mostrar tudo no grafo";
                Some(item(AppIcon::Eye, label, |_| GraphChange::ShowAll, Shortcut::Isolate))
            }
            (false, true) => {
                let label = "Ver esta junto";
                Some(item(AppIcon::Add, label, GraphChange::Join, Shortcut::Together))
            }
            (false, false) => None,
        });
    }
    if filter.is_hidden(&name) {
        items.push(item(AppIcon::Eye, "Mostrar no grafo", GraphChange::Show, Shortcut::Hide));
    } else if !matches!(target, Target::Branch { is_current: true, .. }) {
        items.push(item(AppIcon::Eye, "Ocultar do grafo", GraphChange::Hide, Shortcut::Hide));
    }
    if !is_group {
        items.push(match filter.pinned.contains(&name) {
            true => item(AppIcon::PinOff, "Soltar do topo", GraphChange::Unpin, Shortcut::Pin),
            false => item(AppIcon::Pin, "Fixar no topo", GraphChange::Pin, Shortcut::Pin),
        });
    }
    items
}

/// The items, in groups with a line between them.
pub fn items(target: &Target, around: &Around) -> Vec<Vec<Item>> {
    let switch = |label: &str, place| item(AppIcon::Checkmark, label, Request::Switch(place));
    let create = |label: &str, revision: String, name: String| {
        let request = Request::CreateBranch(Some(Origin { revision, name }));
        item(AppIcon::Branch, label, request).on(Shortcut::CreateBranch)
    };
    // Out of a branch, there is nowhere to join it.
    let merge = |from: Place| {
        let into = around.current.clone()?;
        let label = format!("Mesclar em {into}");
        Some(item(AppIcon::Merge, label, Request::Merge { from, into }))
    };
    let rebase = |revision: String, name: String| {
        let label = format!("Rebasear {} aqui", around.current.as_ref()?);
        Some(item(AppIcon::ArrowSwap, label, Request::Rebase(Origin { revision, name })))
    };
    let arrange = |label: &str, request: Request| {
        let is_in_branch = around.current.is_some();
        is_in_branch.then(|| item(AppIcon::List, label, request).on(Shortcut::Arrange))
    };
    let arrange_onto = |revision: String, name: String| {
        arrange("Rebase interativo até aqui", Request::Arrange(Origin { revision, name }))
    };
    // The same as dragging it over another.
    let merge_in_other = |from: Place| {
        let is_other = |name: &&String| {
            Some(*name) != around.current.as_ref() && from != Place::Branch((*name).clone())
        };
        let others = around.branches.iter().filter(is_other).map(|into| {
            let request = Request::Merge { from: from.clone(), into: into.clone() };
            item(AppIcon::Branch, into.as_str(), request)
        });
        let others: Vec<_> = others.collect();
        let label = "Mesclar em outra branch";
        (!others.is_empty()).then(|| item_that(AppIcon::Merge, label, Does::Open(None, others)))
    };
    let merges = |from: Place| merge(from.clone()).into_iter().chain(merge_in_other(from));
    // What is here comes first, to show what the other one has more.
    let compare = |new: Origin| {
        let current = around.current.as_ref()?;
        let request = Request::Compare { old: Origin::of_branch(current), new: Some(new) };
        Some(item(AppIcon::Compare, format!("Comparar com {current}"), request))
    };
    let send = |name: &String| {
        let to = |label: &str, remote: &String| {
            let request = Request::SendTag { remote: remote.clone(), name: name.clone() };
            item(AppIcon::ArrowUp, label, request)
        };
        match around.remotes.as_slice() {
            [] => None,
            [remote] => Some(to("Enviar tag", remote)),
            remotes => {
                let items = remotes.iter().map(|remote| to(remote, remote)).collect();
                Some(item_that(AppIcon::ArrowUp, "Enviar tag", Does::Open(None, items)))
            }
        }
    };
    let copy_name = |name: &str| copy("Copiar nome", name, "Nome copiado");
    let mut groups = match target {
        Target::Branch { name, is_current, can_pull } => {
            let go = switch("Mudar para esta branch", Place::Branch(name.clone()));
            let delete = item(AppIcon::Delete, "Excluir branch", Request::Delete(name.clone()));
            let rename = item(AppIcon::Rename, "Renomear", Request::Rename(name.clone()));
            let full = format!("refs/heads/{name}");
            let rebases = rebase(full.clone(), name.clone());
            let rebases = rebases.into_iter().chain(arrange_onto(full, name.clone())).collect();
            let pull = item(AppIcon::ArrowDown, "Puxar", Request::Pull(name.clone()));
            let push = item(AppIcon::ArrowUp, "Enviar", Request::Push(name.clone()));
            let server = can_pull.then_some(pull).into_iter().chain([push]).collect();
            let request = Request::CreateWorktree(Some(name.clone()));
            let elsewhere = item(AppIcon::FolderOpen, "Abrir em outra pasta", request);
            let finish = around.flow.of(name).map(|(kind, _)| {
                let label = format!("Concluir {}", kind.name());
                item(AppIcon::Flow, label, Request::Finish(name.clone()))
            });
            let others = |items: Vec<Item>| if *is_current { Vec::new() } else { items };
            vec![
                others(vec![go.on(Shortcut::Switch), elsewhere])
                    .into_iter()
                    .chain(finish)
                    .collect(),
                server,
                merges(Place::Branch(name.clone()))
                    .chain(compare(Origin::of_branch(name)))
                    // Not with itself.
                    .filter(|item| !*is_current || matches!(item.does, Does::Open(..)))
                    .chain(others(rebases))
                    .collect(),
                vec![
                    create("Criar branch daqui", format!("refs/heads/{name}"), name.clone()),
                    rename.on(Shortcut::Rename),
                    copy_name(name),
                ],
                others(vec![delete.on(Shortcut::Delete).danger()]),
            ]
        }
        Target::Remote { remote, name } => {
            let (remote, name) = (remote.clone(), name.clone());
            let full = format!("{remote}/{name}");
            let place = Place::Remote { remote: remote.clone(), name: name.clone() };
            let mut first =
                vec![switch("Mudar para esta branch", place.clone()).on(Shortcut::Switch)];
            let origin = Origin::of_place(&place);
            first.extend(merges(place).chain(compare(origin)));
            first.extend(rebase(format!("refs/remotes/{full}"), full.clone()));
            first.extend(arrange_onto(format!("refs/remotes/{full}"), full.clone()));
            let label = format!("Excluir do {remote}");
            let delete = item(AppIcon::Delete, label, Request::DeleteRemote { remote, name });
            vec![
                first,
                vec![
                    create("Criar branch daqui", format!("refs/remotes/{full}"), full.clone()),
                    copy_name(&full),
                ],
                vec![delete.on(Shortcut::Delete).danger()],
            ]
        }
        Target::Tag { name, hash } => vec![
            [
                switch("Mudar para este commit", Place::Commit(hash.clone())).on(Shortcut::Switch),
                create("Criar branch daqui", format!("refs/tags/{name}"), name.clone()),
            ]
            .into_iter()
            .chain(compare(Origin { revision: format!("refs/tags/{name}"), name: name.clone() }))
            .collect(),
            rebase(format!("refs/tags/{name}"), name.clone()).into_iter().collect(),
            vec![send(name)].into_iter().flatten().chain([copy_name(name)]).collect(),
            vec![
                item(AppIcon::Delete, "Excluir tag", Request::DeleteTag(name.clone()))
                    .on(Shortcut::Delete)
                    .danger(),
            ],
        ],
        Target::Commit(hash) => {
            let mark = |icon, label: &str, mark| {
                item(icon, label, Request::Bisect(BisectStep::Mark(mark, hash.clone())))
            };
            let is_head = around.head.as_ref() == Some(hash);
            let named = format!("commit {}", Origin::of_commit(hash).name);
            let one = || vec![hash.clone()];
            // What is already the last one has nowhere to go.
            let apply = around.current.as_ref().filter(|_| !is_head).map(|branch| {
                let label = format!("Aplicar em {branch}");
                item(AppIcon::Paste, label, Request::Apply(one()))
            });
            let back = around.current.as_ref().filter(|_| !is_head).map(|_| {
                let how = |icon, label, how| item(icon, label, Request::Reset(hash.clone(), how));
                let ways = vec![
                    how(AppIcon::Subtract, "Voltam a ficar preparados", Reset::Soft),
                    how(AppIcon::Edit, "Voltam como alterações", Reset::Mixed),
                    how(AppIcon::Delete, "Saem da branch e dos arquivos", Reset::Hard).danger(),
                ];
                let does = Does::Open(Some("Os commits depois deste"), ways);
                item_that(AppIcon::History, "Voltar a branch até aqui", does)
            });
            let again = around.current.as_ref().map(|_| {
                let reword = Request::Reword(hash.clone());
                let reword = item(AppIcon::Edit, "Editar mensagem", reword).on(Shortcut::Rename);
                let split = Request::Split(hash.clone());
                vec![reword, item(AppIcon::SplitHorizontal, "Dividir commit", split)]
            });
            let again = again.unwrap_or_default();
            let revert = around
                .current
                .as_ref()
                .map(|_| item(AppIcon::Undo, "Reverter commit", Request::Revert(one())));
            vec![
                vec![
                    switch("Mudar para este commit", Place::Commit(hash.clone())),
                    create("Criar branch aqui", hash.clone(), named.clone()),
                    item(AppIcon::Tag, "Criar tag aqui", Request::CreateTag(Some(hash.clone())))
                        .on(Shortcut::CreateTag),
                ],
                apply.into_iter().chain(revert).chain(back).collect(),
                again,
                rebase(hash.clone(), named)
                    .into_iter()
                    .chain(arrange(
                        "Rebase interativo a partir daqui",
                        Request::ArrangeFrom(hash.clone()),
                    ))
                    .collect(),
                vec![
                    item(
                        AppIcon::Compare,
                        "Comparar com outro commit",
                        Request::CompareWith(Origin::of_commit(hash)),
                    ),
                    item(
                        AppIcon::Compare,
                        "Comparar com os meus arquivos",
                        Request::Compare { old: Origin::of_commit(hash), new: None },
                    ),
                    copy("Copiar hash", hash, "Hash copiado"),
                ],
                vec![
                    mark(AppIcon::Beaker, "Aqui ainda funcionava (bom)", Mark::Good)
                        .on(Shortcut::Good),
                    mark(AppIcon::Bug, "Aqui já tem o erro (ruim)", Mark::Bad).on(Shortcut::Bad),
                ],
            ]
        }
        Target::Commits(hashes) => {
            let number = hashes.len();
            let on_branch = around.current.as_ref().map(|branch| {
                let apply = format!("Aplicar {number} em {branch}");
                let revert = format!("Reverter {number} commits");
                let join = format!("Juntar {number} commits");
                let joins = Request::JoinCommits(hashes.clone());
                let join = item(AppIcon::SubtractMultiple, join, joins).on(Shortcut::Join);
                let others = vec![
                    item(AppIcon::Paste, apply, Request::Apply(hashes.clone())),
                    item(AppIcon::Undo, revert, Request::Revert(hashes.clone())),
                ];
                [vec![join], others]
            });
            let copy = copy("Copiar hashes", &hashes.join("\n"), "Hashes copiados");
            // From the oldest to the newest.
            let compare = match hashes.as_slice() {
                [new, old] => {
                    let [old, new] = [old, new].map(|hash| Origin::of_commit(hash));
                    let request = Request::Compare { old, new: Some(new) };
                    Some(item(AppIcon::Compare, "Comparar os 2 commits", request))
                }
                _ => None,
            };
            let copies = compare.into_iter().chain([copy]).collect();
            on_branch.into_iter().flatten().chain([copies]).collect()
        }
        Target::Stash(hash) => {
            let of = |action: StashAction| {
                let icon = match action {
                    StashAction::Apply => AppIcon::ArchiveBack,
                    StashAction::Pop => AppIcon::ArrowUp,
                    StashAction::Drop => AppIcon::Delete,
                };
                item(icon, action.name(), Request::Stash(action, hash.clone()))
            };
            vec![
                vec![of(StashAction::Apply), of(StashAction::Pop)],
                vec![of(StashAction::Drop).on(Shortcut::Delete).danger()],
            ]
        }
        Target::Worktree { path, is_here, is_main, is_missing } => {
            let open = item(AppIcon::Add, "Abrir em nova aba", Request::OpenTab(path.clone()));
            let folder =
                item(AppIcon::FolderOpen, "Abrir a pasta", Request::OpenFolder(path.clone()));
            let remove = Request::RemoveWorktree(path.clone());
            let remove = item(AppIcon::Delete, "Remover worktree", remove);
            let when = |is: bool, item: Item| is.then_some(item);
            let there = [
                when(!is_here && !is_missing, open.on(Shortcut::Switch)),
                when(!is_missing, folder),
                Some(copy("Copiar caminho", &path.to_string_lossy(), "Caminho copiado")),
            ];
            let leaves = when(!is_here && !is_main, remove.on(Shortcut::Delete).danger());
            vec![there.into_iter().flatten().collect(), leaves.into_iter().collect()]
        }
        Target::Submodule { path, url, is_started, can_update } => {
            let update = Request::UpdateSubmodules(vec![path.clone()]);
            let update = match is_started {
                true => item(AppIcon::ArrowSync, "Atualizar para o commit do projeto", update),
                false => item(AppIcon::ArrowDown, "Iniciar e baixar", update),
            };
            let open = Request::OpenSubmodule(path.clone());
            let open = item(AppIcon::Add, "Abrir em nova aba", open).on(Shortcut::Switch);
            let remove = Request::RemoveSubmodule(path.clone());
            let remove = item(AppIcon::Delete, "Remover submódulo", remove);
            let there = [can_update.then_some(update), is_started.then_some(open)];
            let address = url.iter().map(|url| copy("Copiar endereço", url, "Endereço copiado"));
            vec![
                there.into_iter().flatten().collect(),
                address.collect(),
                vec![remove.on(Shortcut::Delete).danger()],
            ]
        }
        Target::Submodules => vec![vec![
            item(AppIcon::Add, "Adicionar submódulo", Request::AddSubmodule),
            item(
                AppIcon::ArrowDown,
                "Iniciar e atualizar todos",
                Request::UpdateSubmodules(Vec::new()),
            ),
        ]],
        Target::Group(_) => Vec::new(),
        Target::Server(name) => {
            let fetch = Request::FetchFrom(name.clone());
            vec![
                vec![item(AppIcon::CloudArrowDown, format!("Buscar em {name}"), fetch)],
                vec![
                    item(AppIcon::Link, "Copiar endereço", Request::CopyAddress(name.clone())),
                    item(AppIcon::Settings, "Configurar remotos", Request::Remotes),
                ],
            ]
        }
        Target::Changes => vec![
            vec![
                item(AppIcon::Add, "Preparar tudo", Request::StageAll),
                item(AppIcon::Archive, "Guardar alterações", Request::PutAway),
            ],
            vec![item(AppIcon::Delete, "Descartar tudo", Request::DiscardAll).danger()],
        ],
    };
    if around.is_read_only {
        groups.iter_mut().for_each(|items| {
            items.retain(Item::only_reads);
        });
    }
    groups.retain(|items| !items.is_empty());
    let graph = graph_items(target, &around.seen);
    if !graph.is_empty() {
        // After going there, and before what is about the name.
        let is_copy = |item: &Item| matches!(item.does, Does::Copy(..));
        let at = groups.iter().position(|items| items.iter().any(is_copy));
        groups.insert(at.unwrap_or(groups.len()), graph);
    }
    groups
}

/// What can be done with a branch that was let go over another. Only `current`, that is checked out,
/// can be made again.
pub fn dropped(
    from: &Place,
    into: &str,
    current: Option<&str>,
    preview: &MergePreview,
) -> Vec<Vec<Item>> {
    let name = from.full_name();
    let merge = Request::Merge { from: from.clone(), into: into.to_owned() };
    let way = MergeWay::OnlyForward;
    let forward = Request::Join(Joining { from: from.clone(), into: into.to_owned(), way });
    let forward = item(AppIcon::ArrowRight, format!("Avançar {into} até {name}"), forward);
    let (old, new) = (Origin::of_branch(into), Some(Origin::of_place(from)));
    let compare = Request::Compare { old, new };
    let rebase = Request::Rebase(Origin::of_branch(into));
    let rebase = item(AppIcon::ArrowSwap, format!("Rebasear {name} sobre {into}"), rebase);
    let is_current = matches!(from, Place::Branch(name) if Some(name.as_str()) == current);
    vec![
        vec![
            item(AppIcon::Merge, format!("Mesclar {name} em {into}"), merge),
            Item { is_disabled: !preview.can_forward(), ..forward },
            Item { is_disabled: !is_current, ..rebase },
            item(AppIcon::Compare, "Comparar as duas", compare),
        ],
        vec![item_that(AppIcon::Dismiss, "Não fazer nada", Does::Nothing)],
    ]
}

/// What can be joined with the branch that is checked out, from the toolbar.
pub fn to_merge(references: &References, into: &str) -> Vec<Vec<Item>> {
    let request = |from| Request::Merge { from, into: into.to_owned() };
    let local = references.local.iter().filter(|it| it.name != into);
    let local = local
        .map(|it| item(AppIcon::Branch, it.name.as_str(), request(Place::Branch(it.name.clone()))));
    let remote = references.remote.iter().map(|it| {
        let (remote, name) = (it.remote.clone(), it.name.clone());
        item(AppIcon::Globe, it.full_name(), request(Place::Remote { remote, name }))
    });
    let mut groups = vec![local.collect::<Vec<_>>(), remote.collect()];
    groups.retain(|items| !items.is_empty());
    groups
}
