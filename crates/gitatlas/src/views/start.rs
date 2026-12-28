//! Start screen: what the app is and whether Git is ready.

use gitatlas_core::vcs::git::{GitError, GitVersion};
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    component::{ActiveTheme as _, Icon, StyledExt as _, h_flex, v_flex},
    div, img,
};

use crate::{
    assets::{AppIcon, SYMBOL},
    theme::ui,
};

/// What is known about the `git` installed on the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatus {
    Checking,
    Ready(GitVersion),
    /// Older than the minimum: repositories only open for reading.
    ReadOnly(GitVersion),
    Missing,
    Broken,
}

impl From<Result<GitVersion, GitError>> for GitStatus {
    fn from(version: Result<GitVersion, GitError>) -> Self {
        match version {
            Ok(version) if version.can_write() => Self::Ready(version),
            Ok(version) => Self::ReadOnly(version),
            Err(GitError::NotFound) => Self::Missing,
            Err(_) => Self::Broken,
        }
    }
}

impl GitStatus {
    pub fn text(self) -> SharedString {
        match self {
            Self::Checking => "Procurando o Git".into(),
            Self::Ready(version) => format!("Git {version}").into(),
            Self::ReadOnly(version) => {
                format!("Git {version}: antigo demais, os repositórios abrem só para leitura")
                    .into()
            }
            Self::Missing => "Git não encontrado: instale o Git para usar o GitAtlas".into(),
            Self::Broken => "O Git instalado não respondeu como esperado".into(),
        }
    }
}

pub struct StartView {
    git: GitStatus,
}

impl StartView {
    pub fn new() -> Self {
        Self { git: GitStatus::Checking }
    }

    pub fn git(&self) -> GitStatus {
        self.git
    }

    pub fn set_git(&mut self, git: GitStatus, cx: &mut Context<Self>) {
        self.git = git;
        cx.notify();
    }
}

impl Default for StartView {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for StartView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (icon, color) = match self.git {
            GitStatus::Checking => (AppIcon::Branch, theme.muted_foreground),
            GitStatus::Ready(_) => (AppIcon::Checkmark, theme.success),
            GitStatus::ReadOnly(_) => (AppIcon::Warning, theme.warning),
            GitStatus::Missing | GitStatus::Broken => (AppIcon::Error, theme.danger),
        };
        v_flex().size_full().items_center().justify_center().gap_8().child(
            h_flex().gap_5().child(img(SYMBOL).size(ui(72.))).child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_size(ui(36.))
                            .line_height(ui(44.))
                            .font_semibold()
                            .child("GitAtlas"),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child("O cliente Git livre para Linux"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .pt_2()
                            .child(Icon::new(icon).text_color(color))
                            .child(self.git.text()),
                    ),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{GitError, GitVersion};

    use super::GitStatus;

    #[test]
    fn the_status_follows_what_git_answered() {
        let new = GitVersion::new(2, 43, 0);
        let old = GitVersion::new(2, 19, 0);
        assert_eq!(GitStatus::from(Ok(new)), GitStatus::Ready(new));
        assert_eq!(GitStatus::from(Ok(old)), GitStatus::ReadOnly(old));
        assert_eq!(GitStatus::from(Err(GitError::NotFound)), GitStatus::Missing);
        let odd = GitError::Unexpected("?".into());
        assert_eq!(GitStatus::from(Err(odd)), GitStatus::Broken);
    }
}
