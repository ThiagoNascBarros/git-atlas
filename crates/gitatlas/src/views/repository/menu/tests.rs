use super::*;

fn around(is_read_only: bool) -> Around {
    let branches = ["main", "x"].map(str::to_owned).to_vec();
    let (current, head) = (Some("main".into()), Some("abc".into()));
    let remotes = vec!["origin".into()];
    Around { is_read_only, current, head, branches, remotes, ..Around::default() }
}

fn labels(target: &Target, is_read_only: bool) -> Vec<String> {
    let groups = items(target, &around(is_read_only));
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
    let join = "Mesclar em main, Comparar com main, Rebasear main aqui, Rebase interativo até aqui";
    let other = ["Mudar para esta branch", "Puxar, Enviar", join, common, "Excluir branch"];
    assert_eq!(labels(&branch(false), false), other);
    assert_eq!(labels(&branch(true), false), ["Enviar", common]);
    // Out of a branch, there is nowhere to join it.
    let nowhere = items(&branch(false), &Around::default());
    assert!(nowhere.iter().flatten().all(|item| !item.label.contains(" em ")));
}

#[test]
fn commits_are_made_again_only_in_a_branch() {
    let commit = labels(&Target::Commit("a1".into()), false);
    assert!(commit.contains(&"Editar mensagem, Dividir commit".to_owned()));
    let several = Target::Commits(vec!["b2".into(), "a1".into()]);
    assert_eq!(labels(&several, false)[0], "Juntar 2 commits");
    for target in [several, Target::Commit("a1".into())] {
        let items = items(&target, &Around::default());
        let again = ["Juntar 2 commits", "Editar mensagem", "Dividir commit"];
        assert!(items.iter().flatten().all(|item| !again.contains(&item.label.as_str())));
    }
}

#[test]
fn an_old_git_only_copies_and_compares() {
    let targets = [
        (
            Target::Branch { name: "x".into(), is_current: false, can_pull: true },
            "Comparar com main, Copiar nome",
        ),
        (
            Target::Remote { remote: "origin".into(), name: "x".into() },
            "Comparar com main, Copiar nome",
        ),
        (Target::Tag { name: "v1".into(), hash: "a1".into() }, "Comparar com main, Copiar nome"),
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
        let groups = dropped(&from, "main", Some("x"), &preview(own));
        let items: Vec<_> = groups.iter().flatten().collect();
        assert_eq!(items[0].label, "Mesclar origin/x em main");
        assert_eq!(items[1].label, "Avançar main até origin/x");
        assert_eq!(items[1].is_disabled, own > 0);
    }
}

#[test]
fn only_the_current_branch_let_go_over_another_is_made_again() {
    let preview = MergePreview { own: 1, incoming: 1, conflicts: None };
    let there = Place::Remote { remote: "origin".into(), name: "x".into() };
    let here = Place::Branch("x".into());
    for (from, current, can) in [
        (&here, Some("x"), true),
        (&here, Some("main"), false),
        (&here, None, false),
        (&there, Some("x"), false),
    ] {
        let groups = dropped(from, "main", current, &preview);
        let label = format!("Rebasear {} sobre main", from.full_name());
        let rebase = groups.iter().flatten().find(|it| it.label == label).unwrap();
        assert_eq!(rebase.is_disabled, !can);
        assert_eq!(rebase.does, Does::Ask(Request::Rebase(Origin::of_branch("main"))));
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
