use super::*;
use crate::vcs::git::{BisectStage, Mark};

/// Eight commits, from the oldest to the newest, where the sixth brings the error.
fn ready() -> (Bench, Vec<String>) {
    let bench = bench();
    let hashes = (1..=8)
        .map(|at| bench.sandbox.commit_hash("a.txt", &format!("{at}\n"), &format!("Commit {at}")));
    let hashes = hashes.collect();
    (bench, hashes)
}

impl Bench {
    fn mark(&self, commit: &str, mark: Mark) -> Result<Entry, GitError> {
        self.engine.mark(commit, mark, Carry::IfItFits)
    }

    fn stage_of_bisect(&self) -> BisectStage {
        self.sandbox.repository.bisect().unwrap().unwrap().stage
    }

    /// All that Git keeps about the search.
    fn search(&self) -> String {
        let read = |name: &str| fs::read_to_string(self.sandbox.path().join(".git").join(name));
        let names = ["BISECT_START", "BISECT_LOG", "BISECT_TERMS", "BISECT_EXPECTED_REV"];
        let files = names.map(|name| format!("{name}: {:?}", read(name).ok()));
        format!("{}\n{}", files.join("\n"), self.everything())
    }
}

#[test]
fn finds_the_commit_and_goes_back_to_the_branch() {
    let (bench, hashes) = ready();
    // From the graph, in any order. The first one starts the search.
    let entry = bench.mark(&hashes[0], Mark::Good).unwrap();
    assert_eq!(entry.label, format!("Marcar {} como bom", &hashes[0][..7]));
    let lines: Vec<_> = entry.commands.iter().map(|it| it.line.as_str()).collect();
    assert!(lines[0].ends_with("bisect start"), "{lines:?}");
    assert!(lines[1].ends_with(&format!("bisect good {}", hashes[0])), "{lines:?}");
    assert_eq!(bench.stage_of_bisect(), BisectStage::Choosing);
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    assert_eq!(bench.stage_of_bisect(), BisectStage::Testing { commits: 3, tests: 2 });
    let mut steps = 0;
    let found = loop {
        let bisect = bench.sandbox.repository.bisect().unwrap().unwrap();
        if let BisectStage::Found(commit) = bisect.stage {
            break commit;
        }
        let at: usize = bench.sandbox.read("a.txt").trim().parse().unwrap();
        let mark = if at >= 6 { Mark::Bad } else { Mark::Good };
        bench.mark(&bisect.head, mark).unwrap();
        steps += 1;
        assert!(steps < 5);
    };
    assert_eq!(found.hash, hashes[5]);
    let entry = bench.engine.end_bisect(Carry::IfItFits).unwrap();
    assert_eq!(entry.label, "Encerrar a busca");
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.branch.as_deref(), status.bisect), (Some("main"), None));
    assert_eq!(bench.sandbox.read("a.txt"), "8\n");
}

#[test]
fn every_step_goes_back_and_forth() {
    let (bench, hashes) = ready();
    let mut before = vec![bench.search()];
    let entry = bench.engine.start_bisect().unwrap();
    assert_eq!(entry.label, "Procurar o commit com erro");
    before.push(bench.search());
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    before.push(bench.search());
    bench.mark(&hashes[0], Mark::Good).unwrap();
    before.push(bench.search());
    bench.mark(&hashes[3], Mark::Skipped).unwrap();
    before.push(bench.search());
    bench.engine.end_bisect(Carry::IfItFits).unwrap();
    let end = bench.search();
    for state in before.iter().rev() {
        bench.engine.undo().unwrap().unwrap();
        assert_eq!(bench.search(), *state);
    }
    for state in before[1..].iter().chain([&end]) {
        bench.engine.redo().unwrap().unwrap();
        assert_eq!(bench.search(), *state);
    }
    // Git goes on from where the way back left it.
    bench.engine.undo().unwrap().unwrap();
    bench.sandbox.git(&["bisect", "good"]);
    assert!(matches!(bench.stage_of_bisect(), BisectStage::Testing { .. }));
    // Someone else did that, so there is no way back from here.
    assert!(matches!(bench.engine.undo(), Err(GitError::ChangedOutside(_))));
}

#[test]
fn only_skipped_ones_left_is_not_a_failure() {
    let (bench, hashes) = ready();
    bench.mark(&hashes[2], Mark::Bad).unwrap();
    bench.mark(&hashes[0], Mark::Good).unwrap();
    let entry = bench.mark(&hashes[1], Mark::Skipped).unwrap();
    assert_eq!(entry.error, None);
    assert_eq!(entry.label, format!("Pular {}", &hashes[1][..7]));
    assert_eq!(bench.stage_of_bisect(), BisectStage::Unsure(2));
}

#[test]
fn refuses_a_good_one_that_came_after_a_bad_one() {
    let (bench, hashes) = ready();
    bench.mark(&hashes[2], Mark::Bad).unwrap();
    let before = bench.search();
    for later in [2, 5] {
        let error = bench.mark(&hashes[later], Mark::Good).unwrap_err();
        assert_eq!(error.code(), "good-after-bad");
    }
    bench.mark(&hashes[1], Mark::Good).unwrap();
    bench.engine.undo().unwrap();
    assert_eq!(bench.search(), before);
}

#[test]
fn changes_in_the_way_stop_it_until_someone_chooses() {
    let (bench, hashes) = ready();
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    bench.sandbox.write("a.txt", "8\nmeu\n");
    bench.sandbox.write("novo.txt", "novo\n");
    let before = bench.search();
    let error = bench.mark(&hashes[0], Mark::Good).unwrap_err();
    let GitError::ChangesInTheWay(files) = error else { panic!("{error}") };
    assert_eq!(files, [Path::new("a.txt")]);
    assert_eq!(bench.search(), before);
    bench.engine.mark(&hashes[0], Mark::Good, Carry::PutAway).unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "4\n");
    assert!(bench.sandbox.git(&["stash", "list"]).contains("Antes de marcar"));
    // And on the way back.
    bench.sandbox.write("a.txt", "4\nmeu\n");
    let error = bench.engine.end_bisect(Carry::IfItFits).unwrap_err();
    assert!(matches!(error, GitError::ChangesInTheWay(_)), "{error}");
    bench.engine.end_bisect(Carry::PutAway).unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "8\n");
}

#[test]
fn changes_that_are_not_in_the_way_come_along() {
    let (bench, hashes) = ready();
    bench.sandbox.commit("b.txt", "um\n", "Outro");
    bench.sandbox.write("novo.txt", "novo\n");
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    bench.mark(&hashes[0], Mark::Good).unwrap();
    assert_eq!(bench.sandbox.read("novo.txt"), "novo\n");
    bench.engine.end_bisect(Carry::IfItFits).unwrap();
    assert_eq!(bench.sandbox.read("novo.txt"), "novo\n");
}

#[test]
fn uses_the_words_of_who_started_it() {
    let (bench, hashes) = ready();
    bench.sandbox.git(&["bisect", "start", "--term-new", "lento", "--term-old", "rapido"]);
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    bench.mark(&hashes[0], Mark::Good).unwrap();
    assert!(matches!(bench.stage_of_bisect(), BisectStage::Testing { .. }));
}

#[test]
fn ends_even_when_the_branch_is_gone() {
    let (bench, hashes) = ready();
    bench.sandbox.git(&["switch", "-qc", "x"]);
    bench.mark(&hashes[7], Mark::Bad).unwrap();
    bench.mark(&hashes[0], Mark::Good).unwrap();
    bench.sandbox.git(&["update-ref", "-d", "refs/heads/x"]);
    bench.engine.end_bisect(Carry::IfItFits).unwrap();
    assert_eq!(bench.sandbox.repository.bisect().unwrap(), None);
    assert_eq!(bench.sandbox.read("a.txt"), "4\n");
}

#[test]
fn an_ignored_file_is_never_written_over() {
    let (bench, hashes) = ready();
    // It was in some commits, and then it left them to be only of who works here.
    bench.sandbox.commit(".env", "do projeto\n", "Entra");
    bench.sandbox.commit("a.txt", "9\n", "Meio");
    bench.sandbox.commit("a.txt", "10\n", "Outro");
    bench.sandbox.git(&["rm", "-q", ".env"]);
    let last = bench.sandbox.commit_hash(".gitignore", ".env\n", "Sai");
    bench.sandbox.write(".env", "meu\n");
    bench.mark(&last, Mark::Bad).unwrap();
    let before = bench.search();
    let error = bench.mark(&hashes[7], Mark::Good).unwrap_err();
    let GitError::ChangesInTheWay(files) = error else { panic!("{error}") };
    assert_eq!(files, [Path::new(".env")]);
    assert_eq!(bench.sandbox.read(".env"), "meu\n");
    assert_eq!(bench.search(), before);
}
