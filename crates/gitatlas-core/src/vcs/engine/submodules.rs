//! Other repositories inside this one: bringing them, going to the commit of the project, and
//! taking them out.

use std::{
    ffi::OsStr,
    fs,
    os::unix::ffi::OsStrExt as _,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    super::git::{GitError, Leaving, Network, Submodule},
    Direction, Engine, Entry, Runner,
    copies::remove_empty_folders,
    state::{Delta, State},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSubmodule {
    pub url: String,
    /// Relative to the root of the project.
    pub path: PathBuf,
    /// Without one, the main branch of the other repository.
    pub branch: Option<String>,
}

/// How a submodule was in its folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inner {
    /// Where its history stays.
    kept: String,
    head: String,
    branch: Option<String>,
}

const LIST: &str = ".gitmodules";

impl Engine {
    /// Leaves it ready for the next commit.
    pub fn add_submodule(&self, network: &Network, new: &NewSubmodule) -> Result<Entry, GitError> {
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
        let label = format!("Adicionar submódulo {}", path.display());
        let (before, id) = self.alone(|journal, copies| {
            let state = State::read(self.repository(), &[LIST.into()], copies)?;
            Ok((state, journal.next_id()))
        })?;
        // After the last one left, Git wants the list there while the last commit still has it.
        let list = root.join(LIST);
        let is_first =
            !list.exists() && self.repository().run(["ls-files", "--", LIST])?.is_empty();
        if is_first {
            fs::write(&list, "")?;
        }
        self.check_can_write()?;
        let (command, result) = self.talk(network, &arguments);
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
        let result = result.map_err(|error| why_not(error, new, &path));
        self.alone(|journal, copies| {
            let (next, stopped) = (journal.next_id(), self.repository().operation()?.is_some());
            let mut entry = Entry::without_way_back(next, label, vec![command], stopped, &result);
            if result.is_ok() {
                let after = State::read(self.repository(), &[LIST.into()], copies)?;
                entry.delta = before.delta(&after, false);
                // Others may have written meanwhile, and that is not for this one to take back.
                entry.can_undo =
                    entry.id == id && entry.delta.is_only_of(&[&path, Path::new(LIST)]);
                (entry.before, entry.after) = (before.digest(), after.digest());
                entry.delta.add_inner(self.inner(&path)?);
            }
            journal.add(entry.clone(), copies)?;
            result.map(|()| entry)
        })
    }

    /// How it is in its folder. `None` when it was not started.
    fn inner(&self, path: &Path) -> Result<Option<(PathBuf, Inner)>, GitError> {
        let Some(inside) = self.repository().inside(path) else { return Ok(None) };
        let Some(head) = inside.head()? else { return Ok(None) };
        let kept = inside.run(["rev-parse", "--absolute-git-dir"])?;
        let kept = String::from_utf8_lossy(&kept).trim_end_matches('\n').to_owned();
        let inner = Inner { kept, head, branch: inside.status()?.branch };
        Ok(Some((path.to_owned(), inner)))
    }

    /// Nothing goes back over what is only in the folder of a submodule.
    pub(super) fn check_inner(&self, delta: &Delta, direction: Direction) -> Result<(), GitError> {
        let Some((path, _, true)) = delta.inner(direction) else { return Ok(()) };
        match self.repository().leaving_submodule(&self.find(&path)?)? == Leaving::default() {
            true => Ok(()),
            false => Err(GitError::FolderFirst(path)),
        }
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
            // An old one may have its history in the folder that will be deleted.
            run_at(runner, &["submodule", "absorbgitdirs", "--"], path)?;
            runner.inner = self.inner(path)?;
            run_at(runner, DEINIT, path)?;
            run_at(runner, &["rm", "-q", "--force", "--"], path)?;
            let root = runner.repository().root();
            remove_empty_folders(&root.join(path), root);
            if fs::metadata(root.join(LIST)).is_ok_and(|list| list.len() == 0) {
                runner.run(["rm", "-q", "--force", "--", LIST])?;
            }
            Ok(())
        })
    }
}

const DEINIT: &[&str] = &["submodule", "--quiet", "deinit", "--force", "--"];

fn run_at(runner: &mut Runner<'_>, command: &[&str], path: &Path) -> Result<(), GitError> {
    runner.run(command.iter().map(OsStr::new).chain([path.as_os_str()])).map(|_| ())
}

impl Delta {
    /// While the project still knows it. The engine saw that nothing is lost.
    pub(super) fn leave_inner(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        match self.inner(direction) {
            Some((path, _, true)) if runner.repository().inside(&path).is_some() => {
                run_at(runner, DEINIT, &path)
            }
            _ => Ok(()),
        }
    }

    /// Once the project knows it again: from what stayed in `.git`, without any server.
    pub(super) fn bring_inner(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let Some((path, inner, false)) = self.inner(direction) else { return Ok(()) };
        if !Path::new(&inner.kept).exists() {
            return Ok(());
        }
        let update = ["submodule", "--quiet", "update", "--init", "--checkout", "--no-fetch", "--"];
        run_at(runner, &update, &path)?;
        let (inside, checkout) = (OsStr::new("-C"), ["checkout", "-q"].map(OsStr::new));
        let place = match &inner.branch {
            Some(branch) => vec![OsStr::new(branch)],
            None => vec![OsStr::new("--detach"), OsStr::new(&inner.head)],
        };
        let there = [inside, path.as_os_str()].into_iter().chain(checkout).chain(place);
        // Its branch may be gone by now. The commit of the project will do.
        runner.run(there).map(|_| ()).or(Ok(()))
    }
}

/// What Git says of the other repository, for who is in a window.
fn why_not(error: GitError, new: &NewSubmodule, path: &Path) -> GitError {
    match (error, &new.branch) {
        (GitError::Failed(text), Some(branch)) if text.contains("is not a commit") => {
            GitError::SubmoduleBranchMissing(branch.clone())
        }
        (GitError::Failed(text), _) if text.contains("yet to be born") => GitError::RepositoryEmpty,
        (GitError::Failed(text), _) if text.contains("are ignored by") => {
            GitError::PathIgnored(path.to_owned())
        }
        (error, _) => error,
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
