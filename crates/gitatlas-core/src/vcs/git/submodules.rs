//! Other repositories inside this one, each at the commit that the project chose.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use super::{Commit, GitError, Leaving, Repository, log};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Submodule {
    /// Relative to the root of the project.
    pub path: PathBuf,
    /// Where it comes from.
    pub url: Option<String>,
    /// The commit that the project uses.
    pub project: String,
    /// The commit in the folder. `None` while it was not started.
    pub folder: Option<String>,
    /// How many commits only the folder has, and how many it does not have yet. `None` when the
    /// folder does not know the commit of the project.
    pub apart: Option<(usize, usize)>,
    /// How many files changed in the folder.
    pub changed: usize,
    /// The two sides of a merge chose different commits.
    pub is_conflicted: bool,
}

/// What tells the folder from what the project uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Distance {
    /// The newest ones that only the folder has.
    pub more: Vec<Commit>,
    /// The newest ones that it does not have.
    pub fewer: Vec<Commit>,
}

impl Submodule {
    /// The folder is where the project wants it.
    pub fn is_same(&self) -> bool {
        !self.is_conflicted && self.folder.as_ref() == Some(&self.project)
    }
}

/// The parts of `.gitmodules` that say where each one comes from, by its name.
#[derive(Default)]
struct Origin {
    path: String,
    url: Option<String>,
}

/// As many as fit in the panel.
const SHOWN: &str = "--max-count=20";

impl Repository {
    pub fn submodules(&self) -> Result<Vec<Submodule>, GitError> {
        // Most repositories stop here, without reading the whole index.
        if !self.root().join(".gitmodules").is_file() {
            return Ok(Vec::new());
        }
        let origins = self.origins()?;
        let mut all = Vec::<Submodule>::new();
        for entry in self.run(["ls-files", "--stage", "-z"])?.split(|byte| *byte == 0) {
            let Some(entry) = entry.strip_prefix(b"160000 ") else { continue };
            let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else { continue };
            let about = String::from_utf8_lossy(&entry[..tab]);
            let path = PathBuf::from(OsStr::from_bytes(&entry[tab + 1..]));
            // In a conflict there is one for each side, one after the other.
            if let Some(last) = all.last_mut().filter(|it| it.path == path) {
                last.is_conflicted = true;
                continue;
            }
            let origin = origins.iter().find(|it| Path::new(&it.path) == path);
            let project = about.split(' ').next().unwrap_or_default().to_owned();
            let is_conflicted = !about.ends_with(" 0");
            let url = origin.and_then(|it| it.url.clone());
            all.push(Submodule { path, url, project, is_conflicted, ..Submodule::default() });
        }
        all.iter_mut().for_each(|submodule| self.look_inside(submodule));
        Ok(all)
    }

    fn origins(&self) -> Result<Vec<Origin>, GitError> {
        let pattern = r"^submodule\..*\.(path|url)$";
        let all = ["config", "--file", ".gitmodules", "-z", "--get-regexp", pattern];
        let output = match self.run(all) {
            // Quiet: the file has none.
            Err(GitError::Failed(text)) if text.is_empty() => return Ok(Vec::new()),
            output => output?,
        };
        let mut origins = BTreeMap::<String, Origin>::new();
        for entry in String::from_utf8_lossy(&output).split('\0') {
            let Some((key, value)) = entry.split_once('\n') else { continue };
            let Some((name, field)) = key.rsplit_once('.') else { continue };
            let origin = origins.entry(name.to_owned()).or_default();
            match field {
                "path" => origin.path = value.to_owned(),
                _ => origin.url = Some(value.to_owned()),
            }
        }
        Ok(origins.into_values().collect())
    }

    /// The repository in the folder. Without it, Git would answer about the project.
    pub(crate) fn inside(&self, path: &Path) -> Option<Self> {
        let folder = self.root().join(path);
        folder.join(".git").symlink_metadata().is_ok().then(|| self.at(&folder))
    }

    /// One that cannot be read is still in the list.
    fn look_inside(&self, submodule: &mut Submodule) {
        let Some(inside) = self.inside(&submodule.path) else { return };
        submodule.folder = inside.head().ok().flatten();
        if submodule.folder.is_some() {
            submodule.apart = inside.apart("HEAD", &submodule.project).ok();
        }
        submodule.changed = inside.status().map_or(0, |status| status.changed_files());
    }

    pub fn distance(&self, submodule: &Submodule) -> Result<Distance, GitError> {
        let (Some(inside), Some(_)) = (self.inside(&submodule.path), submodule.apart) else {
            return Ok(Distance::default());
        };
        let commits = |range: String| {
            let format = format!("--format={}", log::FORMAT);
            let output = inside.run(["log", "-z", SHOWN, &format, &range, "--"])?;
            Ok::<_, GitError>(log::parse_all(&output))
        };
        let project = &submodule.project;
        Ok(Distance {
            more: commits(format!("{project}..HEAD"))?,
            fewer: commits(format!("HEAD..{project}"))?,
        })
    }

    /// What nobody would find any more if the folder went to another commit, or away.
    pub fn leaving_submodule(&self, submodule: &Submodule) -> Result<Leaving, GitError> {
        let Some(inside) = self.inside(&submodule.path) else { return Ok(Leaving::default()) };
        // What the project uses comes from somewhere else, or was already chosen.
        let known = submodule.apart.is_some().then_some(submodule.project.as_str());
        Ok(Leaving { ignored: inside.ignored()?, ..inside.leaving_here(known)? })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};

    /// A project with `vendor/lib`, and where it comes from, with three commits.
    fn ready() -> (Sandbox, Sandbox) {
        let library = Sandbox::new();
        for at in ["1", "2", "3"] {
            library.commit("f.txt", at, &format!("Commit {at}"));
        }
        let sandbox = Sandbox::new().with_local_submodules();
        sandbox.commit("a.txt", "um\n", "Um");
        let from = library.path().to_str().unwrap();
        sandbox.git(&["submodule", "--quiet", "add", "--", from, "vendor/lib"]);
        sandbox.git(&["commit", "-qm", "Biblioteca"]);
        (sandbox, library)
    }

    fn only(sandbox: &Sandbox) -> Submodule {
        let mut all = sandbox.repository.submodules().unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    fn inside(sandbox: &Sandbox, arguments: &[&str]) -> String {
        sandbox.git(&[&["-C", "vendor/lib"], arguments].concat()).trim().to_owned()
    }

    #[test]
    fn most_projects_have_none() {
        let sandbox = Sandbox::new();
        assert_eq!(sandbox.repository.submodules().unwrap(), []);
        sandbox.commit("a.txt", "um\n", "Um");
        assert_eq!(sandbox.repository.submodules().unwrap(), []);
    }

    #[test]
    fn tells_how_far_the_folder_is_from_the_project() {
        let (sandbox, library) = ready();
        let tip = library.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let found = only(&sandbox);
        assert_eq!(found.path, Path::new("vendor/lib"));
        assert_eq!(found.url.as_deref(), library.path().to_str());
        assert_eq!((found.project.as_str(), found.folder.as_deref()), (&*tip, Some(&*tip)));
        assert!(found.is_same());
        assert_eq!(sandbox.repository.distance(&found).unwrap(), Distance::default());

        inside(&sandbox, &["checkout", "-q", "HEAD~2"]);
        fs::write(sandbox.path().join("vendor/lib/novo.txt"), "").unwrap();
        let found = only(&sandbox);
        assert_eq!((found.apart, found.changed, found.is_same()), (Some((0, 2)), 1, false));
        let distance = sandbox.repository.distance(&found).unwrap();
        let subjects =
            |commits: &[Commit]| commits.iter().map(|it| it.subject.clone()).collect::<Vec<_>>();
        assert_eq!(subjects(&distance.fewer), ["Commit 3", "Commit 2"]);
        assert!(distance.more.is_empty());

        // The project may choose this one, and then nothing is different.
        sandbox.git(&["add", "vendor/lib"]);
        assert!(only(&sandbox).is_same());
    }

    #[test]
    fn one_that_was_not_started_has_no_commit() {
        let (sandbox, _library) = ready();
        sandbox.git(&["submodule", "--quiet", "deinit", "-f", "--", "vendor/lib"]);
        let found = only(&sandbox);
        assert_eq!((found.folder.as_deref(), found.apart, found.changed), (None, None, 0));
        assert!(!found.is_same());
        assert_eq!(sandbox.repository.leaving_submodule(&found).unwrap(), Leaving::default());
        // Not even a folder.
        fs::remove_dir(sandbox.path().join("vendor/lib")).unwrap();
        assert_eq!(only(&sandbox).folder, None);
    }

    #[test]
    fn the_folder_may_not_know_the_commit_of_the_project() {
        let (sandbox, library) = ready();
        let new = library.commit_hash("f.txt", "4", "Commit 4");
        let entry = format!("160000,{new},vendor/lib");
        sandbox.git(&["update-index", "--cacheinfo", &entry]);
        let found = only(&sandbox);
        assert_eq!((found.project.as_str(), found.apart), (&*new, None));
        assert!(found.folder.is_some() && !found.is_same());
        assert_eq!(sandbox.repository.distance(&found).unwrap(), Distance::default());
    }

    #[test]
    fn a_merge_may_not_know_which_commit_to_use() {
        let (sandbox, library) = ready();
        sandbox.git(&["switch", "-qc", "x"]);
        inside(&sandbox, &["checkout", "-q", "HEAD~1"]);
        inside(
            &sandbox,
            &[
                "-c",
                "user.name=A",
                "-c",
                "user.email=a@b",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "X",
            ],
        );
        sandbox.git(&["commit", "-qam", "X"]);
        sandbox.git(&["switch", "-q", "main"]);
        inside(&sandbox, &["checkout", "-q", "main"]);
        inside(
            &sandbox,
            &[
                "-c",
                "user.name=A",
                "-c",
                "user.email=a@b",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "Y",
            ],
        );
        sandbox.git(&["commit", "-qam", "Y"]);
        sandbox.git_stops(&["merge", "-q", "x"]);
        let found = only(&sandbox);
        assert!(found.is_conflicted && !found.is_same());
        drop(library);
    }

    #[test]
    fn tells_what_would_be_lost() {
        let (sandbox, _library) = ready();
        inside(&sandbox, &["checkout", "-q", "--detach"]);
        let mine = ["-c", "user.name=A", "-c", "user.email=a@b", "commit", "-q"];
        inside(&sandbox, &[&mine[..], &["--allow-empty", "-m", "Solto"]].concat());
        sandbox.write("vendor/lib/f.txt", "mudou\n");
        let found = only(&sandbox);
        assert_eq!((found.apart, found.changed), (Some((1, 0)), 1));
        let leaving = sandbox.repository.leaving_submodule(&found).unwrap();
        assert_eq!((leaving.files.len(), leaving.lonely), (1, 1));
        // What the project uses is not lost, even without a branch.
        sandbox.git(&["add", "vendor/lib"]);
        let leaving = sandbox.repository.leaving_submodule(&only(&sandbox)).unwrap();
        assert_eq!((leaving.files.len(), leaving.lonely), (1, 0));
    }
}
