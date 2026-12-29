use super::*;

fn one() -> (Bench, tempfile::TempDir) {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let server = bench.sandbox.with_server();
    bench.sandbox.commit("a.txt", "dois\n", "Dois");
    (bench, server)
}

fn there(bench: &Bench) -> String {
    let list = bench.sandbox.git(&["ls-remote", "--tags", "--refs", "origin"]);
    list.lines().filter_map(|it| it.split_once("refs/tags/")).map(|(_, name)| name).collect()
}

#[test]
fn makes_light_and_annotated_tags_that_go_back_and_forth() {
    let (bench, _server) = one();
    // It would ask for a message.
    bench.sandbox.git(&["config", "tag.gpgSign", "true"]);
    bench.goes_back_and_forth(|engine| {
        engine.create_tag("v1", "main~1", "  ").unwrap();
    });
    assert_eq!(bench.sandbox.git(&["cat-file", "-t", "v1"]), "commit\n");
    assert_eq!(bench.sandbox.git(&["log", "-1", "--format=%s", "v1"]), "Um\n");
    bench.sandbox.git(&["config", "tag.gpgSign", "false"]);
    bench.goes_back_and_forth(|engine| {
        engine.create_tag("v2", "v1", "Versão 2\n\n# Novidades\n").unwrap();
    });
    assert_eq!(bench.sandbox.git(&["cat-file", "-t", "v2"]), "tag\n");
    let message = bench.sandbox.git(&["tag", "-l", "--format=%(contents)", "v2"]);
    assert_eq!(message.trim(), "Versão 2\n\n# Novidades");
    bench.goes_back_and_forth(|engine| {
        engine.delete_tag("v2").unwrap();
    });
    assert_eq!(bench.sandbox.git(&["tag"]), "v1\n");
}

#[test]
fn says_what_is_wrong_with_a_name() {
    let (bench, _server) = one();
    for name in ["-x", "com espaço", "a..b", "", "HEAD"] {
        assert_eq!(bench.engine.create_tag(name, "HEAD", "").unwrap_err().code(), "bad-tag-name");
    }
    bench.engine.create_tag("v1", "HEAD", "").unwrap();
    assert_eq!(bench.engine.create_tag("v1", "HEAD~1", "").unwrap_err().code(), "tag-exists");
}

#[test]
fn sends_a_tag_and_deletes_it_there() {
    let (bench, _server) = one();
    let network = Network::silent();
    // With a branch of the same name, only the tag goes.
    bench.sandbox.git(&["branch", "v1"]);
    bench.engine.create_tag("v1", "HEAD", "Versão 1").unwrap();
    bench.engine.push_tag(&network, "origin", "v1").unwrap();
    assert_eq!(there(&bench), "v1");
    assert_eq!(bench.sandbox.git(&["ls-remote", "--heads", "origin"]).lines().count(), 1);
    bench.engine.delete_remote_tag(&network, "origin", "v1").unwrap();
    assert_eq!(there(&bench), "");
    let error = bench.engine.delete_remote_tag(&network, "origin", "v1").unwrap_err();
    assert_eq!(error.code(), "tag-not-there");
    assert_eq!(bench.sandbox.git(&["tag"]), "v1\n");
}
