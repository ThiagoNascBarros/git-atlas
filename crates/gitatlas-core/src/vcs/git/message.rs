//! The message of a commit: its title, its description and who helped.

use serde::{Deserialize, Serialize};

use super::{GitError, Repository};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Person {
    pub name: String,
    pub email: String,
}

impl Person {
    /// Reads `Ana <ana@example.com>`.
    fn parse(text: &str) -> Option<Self> {
        let (name, email) = text.trim().strip_suffix('>')?.rsplit_once('<')?;
        let person = Self { name: name.trim().to_owned(), email: email.trim().to_owned() };
        (!person.name.is_empty()).then_some(person)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub title: String,
    pub body: String,
}

/// The lines at the end of a message that programs read, such as `Co-authored-by: Ana <...>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trailers {
    pub coauthors: Vec<Person>,
    /// Name and value, in the order they came.
    pub others: Vec<(String, String)>,
}

impl Message {
    pub fn parse(text: &str) -> Self {
        let (title, body) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
        Self { title: title.trim_end().to_owned(), body: body.trim().to_owned() }
    }

    /// Takes them out of the description.
    pub fn split_trailers(mut self) -> (Self, Trailers) {
        let mut found = Vec::new();
        loop {
            let body = self.body.trim_end();
            let (rest, last) = body.rsplit_once("\n\n").unwrap_or(("", body));
            let Some(mut lines) = trailers(last) else { break };
            lines.append(&mut found);
            found = lines;
            self.body = rest.trim_end().to_owned();
        }
        let mut trailers = Trailers::default();
        for (name, value) in found {
            let person = name.eq_ignore_ascii_case("co-authored-by").then(|| Person::parse(&value));
            match person.flatten() {
                Some(person) if trailers.coauthors.contains(&person) => {}
                Some(person) => trailers.coauthors.push(person),
                None => trailers.others.push((name, value)),
            }
        }
        (self, trailers)
    }

    pub fn text(&self) -> String {
        self.with_coauthors(&[])
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.body.is_empty()
    }

    /// The whole text, with a line for each person in the way that GitHub and others know.
    pub fn with_coauthors(&self, people: &[Person]) -> String {
        let mut text = self.title.clone();
        if !self.body.is_empty() {
            text = format!("{text}\n\n{}", self.body);
        }
        for person in people {
            let line = format!("Co-authored-by: {} <{}>", person.name, person.email);
            if !text.lines().any(|it| it.eq_ignore_ascii_case(&line)) {
                // Lines like this one stay together, at the end.
                let gap = if ends_with_trailers(&text) { "\n" } else { "\n\n" };
                text = format!("{text}{gap}{line}");
            }
        }
        text
    }
}

/// The last paragraph, after the title, only has lines such as `Reviewed-by: Ana`.
fn ends_with_trailers(text: &str) -> bool {
    let Some((_, last)) = text.rsplit_once("\n\n") else { return false };
    last.lines().all(|line| trailer(line).is_some())
}

fn trailer(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(": ")?;
    let is_key = |it: char| it.is_ascii_alphanumeric() || it == '-';
    (!key.is_empty() && key.chars().all(is_key) && !value.trim().is_empty())
        .then_some((key, value.trim()))
}

/// The lines of a paragraph that is only made of them. `Nota: algo` alone is text that someone
/// wrote for people, so at least one has to have a name such as `Signed-off-by`.
fn trailers(paragraph: &str) -> Option<Vec<(String, String)>> {
    let mut found: Vec<(String, String)> = Vec::new();
    for line in paragraph.lines() {
        match (line.starts_with([' ', '\t']), found.last_mut()) {
            // The rest of the line before.
            (true, Some((_, value))) => *value = format!("{value} {}", line.trim()),
            _ => {
                let (key, value) = trailer(line)?;
                found.push((key.to_owned(), value.to_owned()));
            }
        }
    }
    found.iter().any(|(key, _)| key.contains('-')).then_some(found)
}

impl Repository {
    /// The whole message of what is checked out.
    pub fn last_message(&self) -> Result<String, GitError> {
        let output = self.run(["log", "--max-count=1", "--format=%B"])?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }

    /// Who the commits are from. `None` when Git does not know.
    pub fn identity(&self) -> Option<Person> {
        let output = self.run(["var", "GIT_AUTHOR_IDENT"]).ok()?;
        let text = String::from_utf8_lossy(&output);
        let (name, rest) = text.rsplit_once(" <")?;
        let (email, _) = rest.split_once('>')?;
        Some(Person { name: name.to_owned(), email: email.to_owned() })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    fn bia() -> Person {
        Person { name: "Bia".into(), email: "bia@example.com".into() }
    }

    #[test]
    fn a_message_has_a_title_and_a_body() {
        let message = Message::parse("Título\r\n\nUm\n\nDois\n");
        assert_eq!(message, Message { title: "Título".into(), body: "Um\n\nDois".into() });
        assert_eq!(message.with_coauthors(&[]), "Título\n\nUm\n\nDois");
        assert!(Message::parse(" \n").is_empty());
    }

    #[test]
    fn who_helped_goes_with_the_other_lines_of_the_end() {
        let line = "Co-authored-by: Bia <bia@example.com>";
        let with = |text: &str| Message::parse(text).with_coauthors(&[bia()]);
        assert_eq!(with("Título"), format!("Título\n\n{line}"));
        // A title such as this one is not one of them.
        assert_eq!(with("fix: abas"), format!("fix: abas\n\n{line}"));
        assert_eq!(with("T\n\nTexto: sim, texto"), format!("T\n\nTexto: sim, texto\n{line}"));
        assert_eq!(with("T\n\nUm texto"), format!("T\n\nUm texto\n\n{line}"));
        assert_eq!(with("T\n\nRefs: #1"), format!("T\n\nRefs: #1\n{line}"));
        assert_eq!(with(&format!("T\n\n{line}")), format!("T\n\n{line}"));
    }

    #[test]
    fn what_is_for_programs_comes_apart_from_the_text() {
        let split = |text: &str| Message::parse(text).split_trailers();
        let (message, trailers) = split(
            "T\n\nUm texto\n\nCo-Authored-By: Bia <bia@example.com>\nClaude-Session: https://a/b\n\n\
             Co-authored-by: Bia <bia@example.com>\nSigned-off-by: Ana\n  Lima",
        );
        assert_eq!(message, Message { title: "T".into(), body: "Um texto".into() });
        assert_eq!(trailers.coauthors, [bia()]);
        let others = [("Claude-Session", "https://a/b"), ("Signed-off-by", "Ana Lima")];
        assert_eq!(trailers.others, others.map(|(a, b)| (a.to_owned(), b.to_owned())));
        // Even without any other text.
        assert_eq!(split("T\n\nCo-authored-by: Bia <bia@example.com>").0.body, "");
        for text in ["T\n\nNota: algo", "T\n\nUm: a\nTexto que segue", "Co-a: b"] {
            assert_eq!(split(text), (Message::parse(text), Trailers::default()));
        }
    }

    #[test]
    fn tells_who_is_here_and_what_was_said() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um\n\nCom texto");
        assert_eq!(sandbox.repository.last_message().unwrap(), "Um\n\nCom texto");
        let ana = Person { name: "Ana".into(), email: "ana@example.com".into() };
        assert_eq!(sandbox.repository.identity(), Some(ana));
    }
}
