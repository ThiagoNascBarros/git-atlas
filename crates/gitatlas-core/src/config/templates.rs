use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{
    support::fs::{read_json, write_json},
    vcs::git::Message,
};

/// A message to start from, that the user named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub message: Message,
}

/// The ones of a repository, in the order of the menu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Templates {
    pub items: Vec<Template>,
}

impl Templates {
    pub fn load(file: &Path) -> io::Result<Self> {
        read_json(file)
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }

    /// In the place of the one with the same name, if there is one.
    pub fn put(&mut self, template: Template) {
        match self.items.iter_mut().find(|it| it.name == template.name) {
            Some(old) => *old = template,
            None => self.items.push(template),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_only_one_message() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a/templates.json");
        let template = |name: &str, title: &str| Template {
            name: name.into(),
            message: Message { title: title.into(), body: "Por quê:\n".into() },
        };
        let mut templates = Templates::load(&file).unwrap();
        templates.put(template("Correção", "fix: "));
        templates.put(template("Versão", "chore: versão"));
        templates.put(template("Correção", "fix(): "));
        templates.save(&file).unwrap();
        let expected = vec![template("Correção", "fix(): "), template("Versão", "chore: versão")];
        assert_eq!(Templates::load(&file).unwrap().items, expected);
    }
}
