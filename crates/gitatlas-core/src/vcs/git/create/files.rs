//! The files a new repository can start with.

/// What Git should not see in a project of this kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ignore {
    CSharp,
    Cpp,
    Go,
    Java,
    Node,
    Python,
    Rust,
}

/// Left by systems and editors in any project.
const ANYWHERE: &str = "\n# System and editors\n.DS_Store\nThumbs.db\n.idea/\n.vscode/\n*.swp\n";

impl Ignore {
    pub const ALL: [Self; 7] =
        [Self::CSharp, Self::Cpp, Self::Go, Self::Java, Self::Node, Self::Python, Self::Rust];

    pub fn name(self) -> &'static str {
        match self {
            Self::CSharp => "C#",
            Self::Cpp => "C e C++",
            Self::Go => "Go",
            Self::Java => "Java",
            Self::Node => "Node",
            Self::Python => "Python",
            Self::Rust => "Rust",
        }
    }

    pub fn text(self) -> String {
        let own = match self {
            Self::CSharp => "bin/\nobj/\n.vs/\n*.user\nTestResults/\n",
            Self::Cpp => "build/\ncmake-build-*/\n*.o\n*.obj\n*.a\n*.so\n*.exe\n",
            Self::Go => "bin/\n*.test\n*.out\ngo.work\ngo.work.sum\n",
            Self::Java => "target/\nbuild/\n.gradle/\n*.class\nhs_err_pid*.log\n",
            Self::Node => "node_modules/\ndist/\ncoverage/\n.env\n.env.*\n!.env.example\n*.log\n",
            Self::Python => {
                "__pycache__/\n*.py[cod]\n.venv/\nvenv/\nbuild/\ndist/\n*.egg-info/\n.pytest_cache/\n.env\n"
            }
            Self::Rust => "target/\n**/*.rs.bk\n",
        };
        format!("# {}\n{own}{ANYWHERE}", self.name().replace(" e ", " and "))
    }
}

/// What others can do with the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum License {
    Mit,
    Apache,
    Gpl,
    Mpl,
}

impl License {
    pub const ALL: [Self; 4] = [Self::Mit, Self::Apache, Self::Gpl, Self::Mpl];

    pub fn name(self) -> &'static str {
        match self {
            Self::Mit => "MIT",
            Self::Apache => "Apache 2.0",
            Self::Gpl => "GPL 3.0",
            Self::Mpl => "MPL 2.0",
        }
    }

    /// Only the MIT one has the name of who made the project.
    pub(super) fn text(self, owner: Option<&str>) -> String {
        match self {
            Self::Mit => include_str!("licenses/MIT.txt")
                .replace("{year}", &jiff::Zoned::now().year().to_string())
                .replace("{owner}", owner.unwrap_or("the authors")),
            Self::Apache => include_str!("licenses/Apache-2.0.txt").to_owned(),
            Self::Gpl => include_str!("licenses/GPL-3.txt").to_owned(),
            Self::Mpl => include_str!("licenses/MPL-2.0.txt").to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_license_tells_who_made_it() {
        let text = License::Mit.text(Some("Ana"));
        assert!(text.contains(" Ana\n") && !text.contains('{'), "{text}");
        assert!(License::Mit.text(None).contains(" the authors\n"));
        for license in License::ALL {
            assert!(license.text(None).to_lowercase().contains("license"));
        }
    }

    #[test]
    fn every_kind_of_project_ignores_what_it_makes() {
        for (kind, file) in [(Ignore::Rust, "target/"), (Ignore::Node, "node_modules/")] {
            assert!(kind.text().lines().any(|line| line == file));
        }
        assert!(Ignore::ALL.iter().all(|kind| kind.text().contains(".DS_Store")));
    }
}
