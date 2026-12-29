//! The commits of a rebase, what was picked for each one, and what comes out of it. Knows nothing
//! about the screen.

use std::collections::HashMap;

use gitatlas_core::vcs::{
    engine::{Step, StepAction},
    git::{Message, RebaseDraft, Replayed},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Keep,
    Reword,
    /// Goes inside of the one below it.
    Join,
    Drop,
}

impl Action {
    pub const ALL: [Self; 4] = [Self::Keep, Self::Reword, Self::Join, Self::Drop];

    pub fn name(self) -> &'static str {
        match self {
            Self::Keep => "Manter",
            Self::Reword => "Reescrever",
            Self::Join => "Juntar",
            Self::Drop => "Descartar",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub replayed: Replayed,
    pub action: Action,
    /// What is written, that only counts while the action is to reword.
    pub message: Message,
    before: Message,
}

impl Item {
    pub fn hash(&self) -> &str {
        &self.replayed.commit.hash
    }

    /// Someone wrote something else.
    fn is_reworded(&self) -> bool {
        self.action == Action::Reword && self.message != self.before
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The same commit as before.
    None,
    /// With the same message, but in another place or with others inside.
    Again,
    Reworded,
}

/// A commit that comes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// Where the commit that it comes from is in the list.
    pub at: usize,
    /// The ones that go inside of it.
    pub joined: Vec<usize>,
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement {
    /// The newest comes first.
    items: Vec<Item>,
    /// How they were, by their hashes.
    before: Vec<String>,
    /// They already are on top of where they go.
    is_there: bool,
}

impl Arrangement {
    pub fn new(draft: &RebaseDraft) -> Self {
        let messages: &HashMap<_, _> = &draft.messages;
        let item = |replayed: &Replayed| {
            let commit = &replayed.commit;
            let from_title = || Message { title: commit.subject.clone(), body: String::new() };
            let message = messages.get(&commit.hash).cloned().unwrap_or_else(from_title);
            let before = message.clone();
            Item { replayed: replayed.clone(), action: Action::Keep, message, before }
        };
        Self {
            items: draft.plan.commits.iter().map(item).collect(),
            before: draft.plan.commits.iter().map(|it| it.commit.hash.clone()).collect(),
            is_there: draft.plan.is_useless(),
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn find(&self, hash: &str) -> Option<usize> {
        self.items.iter().position(|it| it.hash() == hash)
    }

    pub fn write(&mut self, at: usize, message: Message) {
        self.items[at].message = message;
    }

    /// There is a commit below it to go inside of.
    pub fn can_join(&self, at: usize) -> bool {
        self.items[at + 1..].iter().any(|it| it.action != Action::Drop)
    }

    pub fn set(&mut self, at: usize, action: Action) {
        if action != Action::Join || self.can_join(at) {
            self.items[at].action = action;
            self.settle();
        }
    }

    /// Takes a commit to another place.
    pub fn take(&mut self, from: usize, to: usize) {
        let item = self.items.remove(from);
        self.items.insert(to.min(self.items.len()), item);
        self.settle();
    }

    /// A commit that was going inside of another one, and has none below it any more, stays.
    fn settle(&mut self) {
        let last = self.items.iter().rposition(|it| it.action != Action::Drop);
        if let Some(item) = last.map(|at| &mut self.items[at])
            && item.action == Action::Join
        {
            item.action = Action::Keep;
        }
    }

    /// What comes out, with the newest first.
    pub fn result(&self) -> Vec<Made> {
        let mut made: Vec<Made> = Vec::new();
        for (at, item) in self.items.iter().enumerate().rev() {
            match (item.action, made.last_mut()) {
                (Action::Drop, _) => {}
                (Action::Join, Some(below)) => below.joined.push(at),
                _ => made.push(Made { at, joined: Vec::new(), change: Change::None }),
            }
        }
        let mut is_same = self.is_there;
        for (made, before) in made
            .iter_mut()
            .zip(self.before.iter().rev().map(Some).chain([None].into_iter().cycle()))
        {
            let item = &self.items[made.at];
            let is_reworded = item.is_reworded();
            is_same &= !is_reworded
                && made.joined.is_empty()
                && before.is_some_and(|it| it == item.hash());
            made.change = match (is_reworded, is_same) {
                (true, _) => Change::Reworded,
                (_, true) => Change::None,
                _ => Change::Again,
            };
        }
        made.reverse();
        made
    }

    /// Nothing would change.
    pub fn is_useless(&self) -> bool {
        let result = self.result();
        result.len() == self.items.len() && result.iter().all(|it| it.change == Change::None)
    }

    /// Every message that someone is writing has a title.
    pub fn has_titles(&self) -> bool {
        let is_missing =
            |it: &Item| it.action == Action::Reword && it.message.title.trim().is_empty();
        !self.items.iter().any(is_missing)
    }

    /// How many sent commits would not be the same any more.
    pub fn sent(&self) -> usize {
        let result = self.result();
        let same = result.iter().filter(|it| it.change == Change::None);
        let same = same.filter(|it| self.items[it.at].replayed.is_sent).count();
        self.items.iter().filter(|it| it.replayed.is_sent).count() - same
    }

    /// For the engine, that starts with the oldest.
    pub fn steps(&self) -> Vec<Step> {
        let step = |item: &Item| Step {
            commit: item.hash().to_owned(),
            action: match item.action {
                Action::Reword if item.is_reworded() => {
                    StepAction::Reword(item.message.with_coauthors(&[]))
                }
                Action::Keep | Action::Reword => StepAction::Keep,
                Action::Join => StepAction::Join,
                Action::Drop => StepAction::Drop,
            },
        };
        self.items.iter().rev().map(step).collect()
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{Commit, RebasePlan};

    use super::*;

    /// Three commits, `c` being the newest. All but it were sent.
    fn three(is_there: bool) -> Arrangement {
        let commit = |name: &str| Commit {
            hash: name.to_owned(),
            parents: Vec::new(),
            author: "Ana".into(),
            email: "ana@example.com".into(),
            time: Default::default(),
            subject: name.to_uppercase(),
        };
        let commits =
            ["c", "b", "a"].map(|name| Replayed { commit: commit(name), is_sent: name != "c" });
        let plan = RebasePlan {
            tip: "c".into(),
            branch: Some("x".into()),
            commits: commits.to_vec(),
            merges: 0,
            changed: 0,
            is_there,
        };
        Arrangement::new(&RebaseDraft { plan, base: commit("base"), messages: HashMap::new() })
    }

    /// Such as `c+b a=`: `b` is inside of `c`, and `a` is the same as before.
    fn outcome(arrangement: &Arrangement) -> String {
        let name = |at: usize| arrangement.items()[at].hash().to_owned();
        let made = arrangement.result().into_iter().map(|made| {
            let joined = made.joined.iter().map(|at| format!("+{}", name(*at)));
            let sign = match made.change {
                Change::None => "=",
                Change::Again => "",
                Change::Reworded => "*",
            };
            name(made.at) + &joined.collect::<String>() + sign
        });
        made.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn tells_what_comes_out() {
        let mut it = three(true);
        assert_eq!((outcome(&it).as_str(), it.is_useless(), it.sent()), ("c= b= a=", true, 0));
        it.set(0, Action::Join);
        assert_eq!((outcome(&it).as_str(), it.is_useless(), it.sent()), ("b+c a=", false, 1));
        it.set(1, Action::Drop);
        assert_eq!((outcome(&it).as_str(), it.sent()), ("a+c", 2));
        it.set(2, Action::Drop);
        assert_eq!(outcome(&it), "c", "não há mais onde entrar");
        assert_eq!(outcome(&three(false)), "c b a");
        assert!(!three(false).is_useless());
    }

    #[test]
    fn the_order_changes() {
        let mut it = three(true);
        it.take(0, 1);
        assert_eq!(outcome(&it), "b c a=");
        it.take(1, 0);
        assert!(it.is_useless());
        it.set(1, Action::Join);
        it.take(1, 2);
        assert_eq!(outcome(&it), "c a b", "o mais antigo não tem onde entrar");
        assert!(!it.can_join(2) && it.can_join(1));
        it.set(2, Action::Join);
        assert_eq!(it.items()[2].action, Action::Keep);
    }

    #[test]
    fn a_message_only_counts_if_it_changes() {
        let mut it = three(true);
        it.set(1, Action::Reword);
        assert!(it.is_useless());
        it.write(1, Message { title: "Novo".into(), body: "Por quê.".into() });
        assert_eq!(outcome(&it), "c b* a=");
        let steps: Vec<_> = it.steps().into_iter().map(|it| (it.commit, it.action)).collect();
        let reword = StepAction::Reword("Novo\n\nPor quê.".into());
        let expected = [("a", StepAction::Keep), ("b", reword), ("c", StepAction::Keep)];
        assert_eq!(steps, expected.map(|(commit, action)| (commit.to_owned(), action)));
        it.write(1, Message::default());
        assert!(!it.has_titles());
        it.set(1, Action::Keep);
        assert!(it.has_titles() && it.is_useless());
    }
}
