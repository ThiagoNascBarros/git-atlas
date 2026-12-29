//! Other repositories inside this one: bringing them, going to the commit of the project, and
//! taking them out.

use std::{
    ffi::OsStr,
    fs,
    os::unix::ffi::OsStrExt as _,
    path::{Component, Path, PathBuf},
};

use super::{
    super::git::{GitError, Leaving, Network, Submodule},
    Engine, Entry,
    copies::remove_empty_folders,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSubmodule {
    pub url: String,
    /// Relative to the root of the project.
    pub path: PathBuf,
    /// Without one, the main branch of the other repository.
    pub branch: Option<String>,
}

const LIST: &str = ".gitmodules";

impl Engine {
    /// Leaves it ready for the next commit.
    pub fn add_submodule(&self, network: &Network, new: &NewSubmodule) -> Result<(), GitError> {
        let root = self.repository().root();
        let path = inside_the_project(&new.path)?;
        let folder = root.join(&path);
        let was_there = folder.symlink_metadata().is_ok();
        if was_there && !fs::read_dir(&folder).is_ok_and(|mut files| files.next().is_none()) {
            return Err(GitError::FolderTaken(path));
        }
        // What one that already left had is still there, and may be wanted back.
        let name = path.to_string_lossy().into_owned();
        let names = (1..).map(|at| if at == 1 { name.clone() } else { format!("{name}-{at}") });
        let mut kept = PathBuf::new();
        let mut chosen = String::new();
        for name in names {
            (kept, chosen) = (self.kept(&name)?, name);
            if !kept.exists() {
                break;
            }
        }
        let mut arguments = ["submodule", "add", "--progress", "--name"].map(OsStr::new).to_vec();
        arguments.push(OsStr::new(&chosen));
        if let Some(branch) = &new.branch {
            arguments.extend([OsStr::new("--branch"), OsStr::new(branch)]);
        }
        arguments.extend([OsStr::new("--"), OsStr::new(&new.url), path.as_os_str()]);
        // After the last one left, Git wants the list there while the last commit still has it.
        let list = root.join(LIST);
        let is_first =
            !list.exists() && self.repository().run(["ls-files", "--", LIST])?.is_empty();
        if is_first {
            fs::write(&list, "")?;
        }
        let label = format!("Adicionar submódulo {}", path.display());
        let result = self.online(network, &label, &arguments);
        if result.is_err() && self.find(&path).is_err() {
            // Git leaves what it already brought, and it would be in the way of another try.
            if is_first {
                fs::remove_file(&list).ok();
            }
            fs::remove_dir_all(&kept).ok();
            fs::remove_dir_all(&folder).ok();
            if was_there {
                fs::create_dir(&folder).ok();
            } else {
                remove_empty_folders(&folder, root);
            }
        }
        result
    }

    /// Where the history of a submodule stays.
    fn kept(&self, name: &str) -> Result<PathBuf, GitError> {
        let repository = self.repository();
        let path = repository.run(["rev-parse", "--git-path", &format!("modules/{name}")])?;
        let path = path.strip_suffix(b"\n").unwrap_or(&path);
        Ok(repository.root().join(OsStr::from_bytes(path)))
    }

    fn find(&self, path: &Path) -> Result<Submodule, GitError> {
        let mut all = self.repository().submodules()?.into_iter();
        all.find(|it| it.path == path).ok_or_else(|| GitError::SubmoduleGone(path.to_owned()))
    }

    /// Puts each one at the commit of the project, and starts the ones that were not. Without any
    /// path, does it to all of them.
    pub fn update_submodules(&self, network: &Network, paths: &[PathBuf]) -> Result<(), GitError> {
        let all = self.repository().submodules()?;
        let moves =
            |it: &&Submodule| (paths.is_empty() || paths.contains(&it.path)) && !it.is_same();
        for submodule in all.iter().filter(moves) {
            if self.repository().leaving_submodule(submodule)?.lonely > 0 {
                return Err(GitError::SubmoduleLonely(submodule.path.clone()));
            }
        }
        let label = match paths {
            [path] => format!("Atualizar submódulo {}", path.display()),
            _ => "Atualizar submódulos".to_owned(),
        };
        let update = ["submodule", "update", "--init", "--recursive", "--progress", "--"];
        let paths = paths.iter().map(|path| path.as_os_str());
        let arguments: Vec<_> = update.into_iter().map(OsStr::new).chain(paths).collect();
        self.online(network, &label, &arguments).map_err(|error| match error {
            GitError::Failed(text) if text.contains("would be overwritten by checkout") => {
                GitError::SubmoduleChanged
            }
            error => error,
        })
    }

    /// `known` is what the user agreed to lose: with anything else there, nothing is done. What was
    /// committed there stays in `.git`, so that it can come back.
    pub fn remove_submodule(&self, path: &Path, known: &Leaving) -> Result<Entry, GitError> {
        let submodule = self.find(path)?;
        if self.repository().leaving_submodule(&submodule)? != *known {
            return Err(GitError::WorktreeChanged);
        }
        let label = format!("Remover submódulo {}", path.display());
        self.perform(label, &[LIST.into()], |runner| {
            let steps: [&[&str]; 3] = [
                // An old one may have its history in the folder that will be deleted.
                &["submodule", "absorbgitdirs", "--"],
                &["submodule", "--quiet", "deinit", "--force", "--"],
                &["rm", "-q", "--force", "--"],
            ];
            for step in steps {
                let step = step.iter().map(OsStr::new);
                runner.run(step.chain([path.as_os_str()]))?;
            }
            let root = runner.repository().root();
            remove_empty_folders(&root.join(path), root);
            if fs::metadata(root.join(LIST)).is_ok_and(|list| list.len() == 0) {
                runner.run(["rm", "-q", "--force", "--", LIST])?;
            }
            Ok(())
        })
    }
}

/// As Git writes it, for a folder that can be inside the project.
fn inside_the_project(path: &Path) -> Result<PathBuf, GitError> {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(name) if name != ".git" => clean.push(name),
            _ => return Err(GitError::OutsideTheProject(path.to_owned())),
        }
    }
    match clean.as_os_str().is_empty() {
        true => Err(GitError::OutsideTheProject(path.to_owned())),
        false => Ok(clean),
    }
}
