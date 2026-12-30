//! The other programs of the user, to solve conflicts, compare and edit files.

mod launch;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};

pub use self::launch::Errand;
use crate::{
    support::program,
    vcs::git::{Git, Repository},
};

/// The names VS Code has, and its free builds.
const VS_CODE: [&str; 3] = ["code", "codium", "code-oss"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    /// The one in `merge.tool` or `diff.tool`.
    #[default]
    Git,
    Olaria,
    VsCode,
    Meld,
    #[serde(rename = "kdiff3")]
    KDiff3,
    /// A command that the user wrote.
    Custom,
}

impl ToolChoice {
    pub fn name(self) -> &'static str {
        match self {
            Self::Git => "A do Git",
            Self::Olaria => "Olaria",
            Self::VsCode => "VS Code",
            Self::Meld => "Meld",
            Self::KDiff3 => "KDiff3",
            Self::Custom => "Outra",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSetting {
    pub choice: ToolChoice,
    /// For [`ToolChoice::Custom`]. It stays when the choice is another one.
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSettings {
    pub merge: ToolSetting,
    pub compare: ToolSetting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Merge,
    Compare,
}

impl Purpose {
    /// Where the choice of the user is, the most specific first. The ones for programs with
    /// windows win, as in `git mergetool --gui`.
    fn settings(self) -> &'static [&'static str] {
        match self {
            Self::Merge => &["merge.guitool", "merge.tool"],
            Self::Compare => &["diff.guitool", "merge.guitool", "diff.tool", "merge.tool"],
        }
    }

    fn mode(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Compare => "diff",
        }
    }

    /// The ones that can do it.
    pub fn choices(self) -> &'static [ToolChoice] {
        use ToolChoice::{Custom, Git, KDiff3, Meld, Olaria, VsCode};
        match self {
            Self::Merge => &[Git, Olaria, VsCode, Meld, KDiff3, Custom],
            Self::Compare => &[Git, VsCode, Meld, KDiff3, Custom],
        }
    }
}

/// How to run it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Way {
    /// With this name in Git, that knows the arguments of each one.
    Git(String),
    Olaria(PathBuf),
    VsCode(PathBuf),
    Command(String),
}

/// A program that is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    name: String,
    way: Way,
}

impl Tool {
    fn of_git(name: &str) -> Self {
        let shown = match name {
            "meld" => "Meld",
            "kdiff3" => "KDiff3",
            "vscode" | "code" => "VS Code",
            "olaria" => "Olaria",
            "bc" | "bc3" | "bc4" => "Beyond Compare",
            "p4merge" => "P4Merge",
            "smerge" => "Sublime Merge",
            "diffuse" => "Diffuse",
            "kompare" => "Kompare",
            "gvimdiff" | "gvimdiff1" | "gvimdiff2" | "gvimdiff3" => "gVim",
            other => other,
        };
        Self { name: shown.to_owned(), way: Way::Git(name.to_owned()) }
    }

    /// `None` for an empty command.
    fn of_command(command: &str) -> Option<Self> {
        let program = command.split_whitespace().next()?.trim_matches(['"', '\'']);
        let name = Path::new(program).file_name()?.to_string_lossy().into_owned();
        Some(Self { name, way: Way::Command(command.to_owned()) })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// For after a verb: `no Meld`, `na Olaria`.
    pub fn place(&self) -> String {
        let article = if self.name == "Olaria" { "na" } else { "no" };
        format!("{article} {}", self.name)
    }
}

/// What Git has as the tool for something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Configured {
    /// The setting and what it says, such as `merge.tool` and `meld`.
    pub setting: Option<(&'static str, String)>,
    /// Without a setting, the first one that is installed. `None` when it can't be opened.
    pub tool: Option<Tool>,
}

impl Configured {
    /// It can't open a window.
    pub fn needs_terminal(&self) -> bool {
        self.setting.as_ref().is_some_and(|(_, name)| needs_terminal(name))
    }
}

fn needs_terminal(name: &str) -> bool {
    ["vimdiff", "nvimdiff", "emerge"].iter().any(|it| name.starts_with(it))
}

/// The programs there are, and what each one is for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Toolbox {
    pub git_merge: Configured,
    pub git_compare: Configured,
    /// The known ones that are installed.
    pub installed: Vec<ToolChoice>,
    /// The ones that the user chose, if they are there.
    pub merge: Option<Tool>,
    pub compare: Option<Tool>,
    /// Opens a file to be written.
    pub editor: Option<Tool>,
    /// All that solve conflicts, with the chosen one first.
    pub mergers: Vec<Tool>,
}

impl Toolbox {
    /// Blocks: it asks Git about each of them.
    pub fn read(git: &Git, folder: &Path, settings: &ToolSettings) -> Self {
        let find = |names: &[&str]| names.iter().find_map(|name| program::find(name.as_ref()));
        let olaria =
            find(&["olaria"]).map(|it| Tool { name: "Olaria".into(), way: Way::Olaria(it) });
        let vs_code =
            find(&VS_CODE).map(|it| Tool { name: "VS Code".into(), way: Way::VsCode(it) });
        let [merge, compare] = [Purpose::Merge, Purpose::Compare].map(|purpose| {
            let setting =
                purpose.settings().iter().find_map(|name| Some((*name, git.config(folder, name)?)));
            let mut names = vec!["meld", "kdiff3"];
            names.extend(setting.iter().map(|(_, name)| name.as_str()));
            names.retain(|name| !needs_terminal(name));
            let known = known_to_git(git, folder, purpose, &names);
            let of_git = |name: &str| known.iter().any(|it| it == name).then(|| Tool::of_git(name));
            let known = |choice: ToolChoice| match choice {
                ToolChoice::Olaria => olaria.clone().filter(|_| purpose == Purpose::Merge),
                ToolChoice::VsCode => vs_code.clone(),
                ToolChoice::Meld => of_git("meld"),
                ToolChoice::KDiff3 => of_git("kdiff3"),
                ToolChoice::Git | ToolChoice::Custom => None,
            };
            use ToolChoice::{KDiff3, Meld, Olaria, VsCode};
            let known = [Meld, KDiff3, VsCode, Olaria].map(|it| (it, known(it)));
            let tool = match &setting {
                Some((_, name)) => of_git(name),
                None => known.iter().find_map(|(_, tool)| tool.clone()),
            };
            (Configured { setting, tool }, known)
        });
        let chosen = |setting: &ToolSetting, (configured, known): &(Configured, [_; 4])| {
            match setting.choice {
                ToolChoice::Git => configured.tool.clone(),
                ToolChoice::Custom => Tool::of_command(&setting.command),
                choice => known.iter().find_map(|(it, tool): &(_, Option<Tool>)| {
                    tool.clone().filter(|_| *it == choice)
                }),
            }
        };
        let chosen_merge = chosen(&settings.merge, &merge);
        let chosen_compare = chosen(&settings.compare, &compare);
        let is_editor = |tool: &&Tool| matches!(tool.way, Way::Olaria(_) | Way::VsCode(_));
        let editor = chosen_merge.as_ref().filter(is_editor).cloned().or(vs_code).or(olaria);
        let mut mergers: Vec<Tool> = Vec::new();
        let all = [chosen_merge.clone(), merge.0.tool.clone()].into_iter();
        for tool in all.chain(merge.1.iter().map(|(_, tool)| tool.clone())).flatten() {
            if !mergers.iter().any(|it| it.name == tool.name) {
                mergers.push(tool);
            }
        }
        let installed = merge.1.iter().filter(|(_, tool)| tool.is_some()).map(|(it, _)| *it);
        Self {
            installed: installed.collect(),
            git_merge: merge.0,
            git_compare: compare.0,
            merge: chosen_merge,
            compare: chosen_compare,
            editor,
            mergers,
        }
    }

    pub fn of(repository: &Repository, settings: &ToolSettings) -> Self {
        Self::read(repository.git(), repository.root(), settings)
    }
}

/// The shell library that Git has for this. `git` is the one that GitAtlas uses.
const LIBRARY: &str = r#"git () { command "$GITATLAS_GIT" "$@"; }
. "$(git --exec-path)/git-mergetool--lib"
"#;

/// The ones of these that Git can run: installed, or with a command of the user.
fn known_to_git(git: &Git, folder: &Path, purpose: Purpose, names: &[&str]) -> Vec<String> {
    let each = r#"for name in "$@"; do
    (get_merge_tool_path "$name") >/dev/null 2>&1 && printf '%s\n' "$name"
done
true"#;
    let mut shell = shell(git, folder, purpose, &format!("{LIBRARY}{each}"));
    let output = shell.args(names).stdout(Stdio::piped()).output();
    let text = output.map(|it| it.stdout).unwrap_or_default();
    String::from_utf8_lossy(&text).lines().map(str::to_owned).collect()
}

/// A script of `sh`, in the folder and with nothing of the Git that started the app, if any.
fn shell(git: &Git, folder: &Path, purpose: Purpose, script: &str) -> Command {
    let mut shell = clean(Command::new("/bin/sh"), folder);
    let git: OsString = git.program().to_owned();
    shell.env("GITATLAS_GIT", git).env("TOOL_MODE", purpose.mode());
    shell.args(["-c", script, "gitatlas"]);
    shell
}

fn clean(mut command: Command, folder: &Path) -> Command {
    command.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for variable in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(variable);
    }
    command
}

#[cfg(test)]
mod tests;
