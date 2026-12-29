//! The question before commits and changes leave the branch.

use gitatlas_core::vcs::engine::{Reset, ResetPreview};
use gpui_kit::{App, AppContext as _, Context, Entity, Window};

use super::{Workspace, session::RepositorySession};
use crate::views::delete_form::DeleteForm;

fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

/// What goes, in full, and how to get it back.
fn about(preview: &ResetPreview) -> String {
    let commits = count(preview.total, "commit sai da branch", "commits saem da branch");
    let coming = count(preview.coming, "entra", "entram");
    let files = count(preview.files, "arquivo alterado volta", "arquivos alterados voltam");
    let parts = [
        (preview.total > 0).then_some(commits),
        (preview.coming > 0).then_some(coming),
        (preview.files > 0).then(|| format!("{files} ao que era no commit")),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    let what = match parts.as_slice() {
        [] => "Nenhum arquivo muda".to_owned(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} e {last}", first.join(", ")),
    };
    format!("{what}. O GitAtlas guarda uma cópia, e você pode desfazer.")
}

impl Workspace {
    /// Only what takes changes out of the files is asked about: the rest is all still there.
    pub(super) fn ask_reset(
        session: Entity<RepositorySession>,
        target: String,
        how: Reset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if how != Reset::Hard {
            let this = cx.weak_entity();
            let then = move |problem: Option<String>, cx: &mut App| {
                let Some(problem) = problem else { return };
                this.update(cx, |this, cx| this.report(problem, cx)).ok();
            };
            return session.update(cx, |it, cx| it.reset(target, how, then, cx));
        }
        let preview = session.read(cx).reset_preview(target.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let preview = preview.await;
            this.update_in(cx, |this, window, cx| match preview {
                Ok(preview) => Self::open_reset(session, target, preview, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_reset(
        session: Entity<RepositorySession>,
        target: String,
        preview: ResetPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = session.read(cx).view().read(cx).status().branch.clone().unwrap_or_default();
        let about = about(&preview);
        let hidden = preview.total.saturating_sub(preview.leaving.len());
        let mut commits = preview.leaving;
        if hidden > 0 {
            commits.push((String::new(), count(hidden, "outro commit", "outros commits")));
        }
        let form = cx.new(|_| {
            DeleteForm::new(about, None, "Voltar tudo")
                .while_busy("Voltando...")
                .about_commits(commits)
        });
        let title = format!("Voltar {branch} e os arquivos até este commit?");
        Self::open_question(form, title, window, cx, move |_, then, cx| {
            let target = target.clone();
            session.update(cx, |it, cx| it.reset(target, Reset::Hard, then, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_only_what_happens() {
        let text = |total, coming, files| {
            let text = about(&ResetPreview { leaving: Vec::new(), total, coming, files });
            text.split_once('.').map(|(first, _)| first.to_owned())
        };
        assert_eq!(text(1, 0, 0).as_deref(), Some("1 commit sai da branch"));
        let all =
            "3 commits saem da branch, 1 entra e 2 arquivos alterados voltam ao que era no commit";
        assert_eq!(text(3, 1, 2).as_deref(), Some(all));
        assert_eq!(text(0, 0, 0).as_deref(), Some("Nenhum arquivo muda"));
    }
}
