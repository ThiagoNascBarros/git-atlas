//! The start of a message: the `commit.template` of Git and the types of Conventional Commits.

use std::fs;

use super::{Message, Repository};

/// The types of <https://www.conventionalcommits.org> and of the list that most projects use.
pub const TYPES: [&str; 11] =
    ["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert"];

/// A title such as `feat(graph)!: something`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conventional<'a> {
    pub kind: &'a str,
    /// With the parentheses. Empty when there is none.
    scope: &'a str,
    /// Who uses it has to change something.
    pub is_breaking: bool,
    text: &'a str,
}

impl<'a> Conventional<'a> {
    /// `None` for a title that only happens to have a colon.
    pub fn parse(title: &'a str) -> Option<Self> {
        let (start, text) = title.split_once(':')?;
        let (start, is_breaking) = match start.strip_suffix('!') {
            Some(start) => (start, true),
            None => (start, false),
        };
        let (kind, scope) = start.split_at(start.find('(').unwrap_or(start.len()));
        let is_scope = scope.is_empty() || (scope.len() > 2 && scope.find(')')? + 1 == scope.len());
        let is_known = TYPES.iter().any(|it| it.eq_ignore_ascii_case(kind));
        (is_scope && is_known).then_some(Self { kind, scope, is_breaking, text })
    }
}

/// The same title with this type, in place of the one it had.
pub fn with_type(title: &str, kind: &str) -> String {
    match Conventional::parse(title) {
        Some(it) => {
            let mark = if it.is_breaking { "!" } else { "" };
            format!("{kind}{}{mark}: {}", it.scope, it.text.trim_start())
        }
        None => format!("{kind}: {}", title.trim_start()),
    }
}

/// The type with all that goes with it, such as `feat(graph)!: `, and the rest of the title.
pub fn split_type(title: &str) -> (String, &str) {
    match Conventional::parse(title) {
        Some(it) => {
            let mark = if it.is_breaking { "!" } else { "" };
            (format!("{}{}{mark}: ", it.kind, it.scope), it.text.trim_start())
        }
        None => (String::new(), title),
    }
}

/// The title alone, without the type.
pub fn without_type(title: &str) -> &str {
    split_type(title).1
}

/// Says that the change breaks something, or that it does not. Needs a type to say it in.
pub fn with_breaking(title: &str, is_breaking: bool) -> String {
    let Some(it) = Conventional::parse(title) else { return title.to_owned() };
    let mark = if is_breaking { "!" } else { "" };
    format!("{}{}{mark}:{}", it.kind, it.scope, it.text)
}

/// Without the lines that are only there to help. The first line is the title, even if empty.
fn parse(text: &str, comment: &str) -> Message {
    let mut lines = text.lines().filter(|line| comment.is_empty() || !line.starts_with(comment));
    let title = lines.next().unwrap_or_default().to_owned();
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
    Message { title, body }
}

impl Repository {
    /// What `git commit` would start the message with. `None` when it would be empty.
    pub fn commit_template(&self) -> Option<Message> {
        let config = |arguments: &[&str]| {
            let output = self.run([&["config"], arguments].concat()).ok()?;
            let text = String::from_utf8_lossy(&output).trim_end_matches('\n').to_owned();
            Some(text).filter(|text| !text.is_empty())
        };
        let path = config(&["--type=path", "--get", "commit.template"])?;
        // From the root, as Git does.
        let text = fs::read(self.root().join(path)).ok()?;
        let comment = config(&["--get-regexp", "^core\\.comment(char|string)$"]);
        let comment = comment.as_deref().and_then(|it| it.lines().last()?.split_once(' '));
        let comment = comment.map_or("#", |(_, it)| if it == "auto" { "#" } else { it });
        let message = parse(&String::from_utf8_lossy(&text), comment);
        Some(message).filter(|it| !it.title.trim().is_empty() || !it.body.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    #[test]
    fn a_type_takes_the_place_of_another() {
        for (title, expected) in [
            ("", "fix: "),
            ("abas somem", "fix: abas somem"),
            ("feat: abas", "fix: abas"),
            ("Feat(graph)!: abas: cores", "fix(graph)!: abas: cores"),
            ("Nota: abas", "fix: Nota: abas"),
            ("feat(: abas", "fix: feat(: abas"),
        ] {
            assert_eq!(with_type(title, "fix"), expected);
        }
    }

    #[test]
    fn the_type_comes_apart_from_the_title() {
        assert_eq!(split_type("feat(a)!:  b: c"), ("feat(a)!: ".into(), "b: c"));
        assert_eq!(split_type("fix:"), ("fix: ".into(), ""));
        assert_eq!(split_type("Nota: abas"), (String::new(), "Nota: abas"));
    }

    #[test]
    fn a_change_can_break_something() {
        assert_eq!(with_breaking("feat(a): b", true), "feat(a)!: b");
        assert_eq!(with_breaking("feat!: b", false), "feat: b");
        assert_eq!(with_breaking("sem tipo", true), "sem tipo");
        assert!(Conventional::parse("feat!: b").unwrap().is_breaking);
    }

    #[test]
    fn reads_the_template_that_git_uses() {
        let sandbox = Sandbox::new();
        let template = || sandbox.repository.commit_template();
        let message = |title: &str, body: &str| Message { title: title.into(), body: body.into() };
        assert_eq!(template(), None);
        sandbox.git(&["config", "commit.template", ".github/modelo.txt"]);
        assert_eq!(template(), None);
        sandbox.write(
            ".github/modelo.txt",
            "# Título em até 72 letras\n\nPor quê:\n\n# Fim\nRefs: #\n",
        );
        assert_eq!(template(), Some(message("", "Por quê:\n\nRefs: #")));
        sandbox.write(".github/modelo.txt", "ATLAS-: \n# Só isto\n");
        assert_eq!(template(), Some(message("ATLAS-: ", "")));
        sandbox.git(&["config", "core.commentChar", ";"]);
        assert_eq!(template(), Some(message("ATLAS-: ", "# Só isto")));
        sandbox.git(&["config", "core.commentChar", "auto"]);
        sandbox.write(".github/modelo.txt", "# Só ajuda\n\n");
        assert_eq!(template(), None);
    }
}
