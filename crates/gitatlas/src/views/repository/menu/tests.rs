use gitatlas_core::vcs::git::MergePreview;

use super::{items::graph_items, *};

fn around(is_read_only: bool) -> Around {
    let branches = ["main", "x"].map(str::to_owned).to_vec();
    let (current, head) = (Some("main".into()), Some("abc".into()));
    let remotes = vec!["origin".into()];
    Around { is_read_only, current, head, branches, remotes, ..Around::default() }
}

fn labels(target: &Target, is_read_only: bool) -> Vec<String> {
    lines(&items(target, &around(is_read_only)))
}

fn lines(groups: &[Vec<Item>]) -> Vec<String> {
    let line = |items: &Vec<Item>| {
        let labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
        labels.join(", ")
    };
    groups.iter().map(line).collect()
}

#[test]
fn the_current_branch_has_nowhere_to_go_and_stays() {
    let branch =
        |is_current| Target::Branch { name: "x".into(), is_current, can_pull: !is_current };
    let common = "Criar branch daqui, Renomear, Copiar nome";
    let graph = "Ver só esta no grafo, Ocultar do grafo, Fixar no topo";
    let other = [
        "Mudar para esta branch, Abrir em outra pasta",
        "Puxar, Enviar",
        "Mesclar em main, Comparar com main",
        graph,
        common,
        "Excluir branch",
    ];
    assert_eq!(labels(&branch(false), false), other);
    let graph = "Ver só esta no grafo, Fixar no topo";
    assert_eq!(labels(&branch(true), false), ["Enviar", graph, common]);
    // Out of a branch, there is nowhere to join it.
    let nowhere = items(&branch(false), &Around::default());
    assert!(nowhere.iter().flatten().all(|item| !item.label.starts_with("Mesclar")));
}

#[test]
fn the_graph_offers_what_can_change() {
    let filter = |names: &[&str]| {
        let mut seen = Seen::default();
        for name in names {
            seen.filter.change(GraphChange::Join(format!("refs/heads/{name}")));
        }
        seen
    };
    let of = |name: &str, seen: &Seen| {
        let target = Target::Branch { name: name.into(), is_current: false, can_pull: false };
        lines(&[graph_items(&target, seen)]).concat()
    };
    let end = "Ocultar do grafo, Fixar no topo";
    let one = filter(&["x"]);
    assert_eq!(of("x", &one), format!("Mostrar tudo no grafo, {end}"));
    assert_eq!(of("y", &one), format!("Ver só esta no grafo, Ver esta junto, {end}"));
    let two = filter(&["x", "y"]);
    assert_eq!(of("x", &two), format!("Ver só esta no grafo, Tirar esta do grafo, {end}"));
    let mut hidden = Seen::default();
    hidden.filter.change(GraphChange::Hide("refs/remotes/origin/".into()));
    hidden.filter.change(GraphChange::Pin("refs/heads/x".into()));
    assert!(of("x", &hidden).ends_with("Ocultar do grafo, Soltar do topo"));
    let group = Target::Group("refs/remotes/origin/".into());
    assert_eq!(lines(&[graph_items(&group, &hidden)]), ["Mostrar no grafo"]);
}

#[test]
fn an_old_git_only_copies_and_compares() {
    // The graph is not in the repository.
    let name =
        "Comparar com main, Ver só esta no grafo, Ocultar do grafo, Fixar no topo, Copiar nome";
    let targets = [
        (Target::Branch { name: "x".into(), is_current: false, can_pull: true }, name),
        (Target::Remote { remote: "origin".into(), name: "x".into() }, name),
        (Target::Tag { name: "v1".into(), hash: "a1".into() }, name),
        (
            Target::Commit("a1".into()),
            "Comparar com outro commit, Comparar com os meus arquivos, Copiar hash",
        ),
        (Target::Commits(vec!["a1".into(), "b2".into()]), "Comparar os 2 commits, Copiar hashes"),
    ];
    for (target, expected) in targets {
        assert_eq!(labels(&target, true).join(", "), expected);
    }
    assert!(labels(&Target::Changes, true).is_empty());
    assert!(labels(&Target::Stash("a1".into()), true).is_empty());
}

#[test]
fn a_branch_let_go_over_another_only_moves_it_when_it_can() {
    let from = Place::Remote { remote: "origin".into(), name: "x".into() };
    let preview = |own| MergePreview { own, incoming: 1, conflicts: None };
    for own in [0, 1] {
        let groups = dropped(&from, "main", &preview(own));
        let items: Vec<_> = groups.iter().flatten().collect();
        assert_eq!(items[0].label, "Mesclar origin/x em main");
        assert_eq!(items[1].label, "Avançar main até origin/x");
        assert_eq!(items[1].is_disabled, own > 0);
    }
}

#[test]
fn any_two_branches_can_be_joined_without_dragging() {
    let branches = ["main", "x", "y"].map(str::to_owned).to_vec();
    let around = Around { branches, ..around(false) };
    let others = |target| {
        let groups = items(&target, &around);
        let opens = |item: &Item| match &item.does {
            Does::Open(_, items) => Some(items.iter().map(|it| it.label.clone()).collect()),
            _ => None,
        };
        groups.iter().flatten().find_map(opens).unwrap_or(Vec::new())
    };
    let branch = |name: &str| Target::Branch {
        name: name.into(),
        is_current: name == "main",
        can_pull: true,
    };
    assert_eq!(others(branch("x")), ["y"]);
    assert_eq!(others(branch("main")), ["x", "y"]);
    let remote = Target::Remote { remote: "origin".into(), name: "x".into() };
    assert_eq!(others(remote), ["x", "y"]);
}
