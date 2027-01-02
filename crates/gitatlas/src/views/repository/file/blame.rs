//! The lines of the file, each with the commit that wrote it beside it.

use std::{ops::Range, ops::RangeInclusive, path::Path};

use gitatlas_core::vcs::git::{Blame, BlamedCommit, BlamedLine};
use gpui_kit::{
    AnyElement, App, Context, HighlightStyle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Role, ScrollEvent,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Rope, highlighter::SyntaxHighlighter, menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use jiff::Timestamp;

use super::{FileEvent, FileView, menu};
use crate::{
    text::ago,
    theme::{colors, ui},
    views::avatar::avatar,
};

const ROW: f32 = 20.;
const GUTTER: f32 = 280.;
/// Of a line that has more, the rest is not drawn.
const MOST_LETTERS: usize = 2_000;
const TAB: &str = "    ";

/// The lines as they are drawn. Making one takes time: do it in the background.
pub struct BlameText {
    commits: Vec<BlamedCommit>,
    lines: Vec<BlamedLine>,
    /// How new each commit is among them, from 0 to 1.
    ages: Vec<f32>,
    /// Where each line starts in the text that has the colors.
    starts: Vec<usize>,
    highlighter: SyntaxHighlighter,
    longest: usize,
    problem: Option<&'static str>,
}

impl BlameText {
    pub fn new(blame: Blame, path: &Path) -> Self {
        let (commits, mut lines, mut problem) = match blame {
            Blame::Lines { commits, lines } => (commits, lines, None),
            Blame::Binary => {
                (vec![], vec![], Some("Arquivo binário, sem linhas para mostrar de quem são."))
            }
            Blame::TooLarge => (vec![], vec![], Some("O arquivo é grande demais para o blame.")),
        };
        if lines.is_empty() {
            problem = problem.or(Some("O arquivo está vazio."));
        }
        let (mut text, mut starts) = (String::new(), Vec::with_capacity(lines.len()));
        for line in &mut lines {
            if line.text.contains('\t') {
                line.text = line.text.replace('\t', TAB);
            }
            if let Some((end, _)) = line.text.char_indices().nth(MOST_LETTERS) {
                line.text.truncate(end);
            }
            starts.push(text.len());
            text.push_str(&line.text);
            text.push('\n');
        }
        let mut highlighter = SyntaxHighlighter::new(&language(path));
        highlighter.update(None, &Rope::from_str(&text), None);
        let longest = lines.iter().map(|line| line.text.chars().count()).max().unwrap_or(0);
        Self { ages: ages(&commits), commits, lines, starts, highlighter, longest, problem }
    }

    /// For when Git could not tell.
    pub fn unread() -> Self {
        let blame = Blame::Lines { commits: Vec::new(), lines: Vec::new() };
        let problem = Some("Não foi possível ler quem escreveu este arquivo.");
        Self { problem, ..Self::new(blame, Path::new("")) }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Why there are no lines.
    pub(super) fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    pub(super) fn commit_of(&self, line: usize) -> Option<&BlamedCommit> {
        self.commits.get(self.lines.get(line)?.commit)
    }

    /// The lines around this one that came with the same commit.
    fn block(&self, line: usize) -> Range<usize> {
        let Some(commit) = self.lines.get(line).map(|it| it.commit) else { return line..line };
        let is_other = |it: &BlamedLine| it.commit != commit;
        let start = self.lines[..line].iter().rposition(is_other).map_or(0, |at| at + 1);
        let end = self.lines[line..].iter().position(is_other);
        start..end.map_or(self.lines.len(), |at| line + at)
    }

    /// The colors of these lines, each with ranges of its own.
    fn colors(&self, lines: Range<usize>, cx: &App) -> Vec<Vec<(Range<usize>, HighlightStyle)>> {
        let mut found = vec![Vec::new(); lines.len()];
        let (Some(first), Some(last)) = (lines.clone().next(), lines.clone().next_back()) else {
            return found;
        };
        let (Some(from), Some(end)) = (self.starts.get(first), self.starts.get(last)) else {
            return found;
        };
        let whole = *from..end + self.lines[last].text.len();
        let theme = cx.theme().highlight_theme.clone();
        for (range, style) in self.highlighter.styles(&whole, &*theme) {
            let mut at = self.starts.partition_point(|start| *start <= range.start) - 1;
            while at <= last && self.starts[at] < range.end {
                let (start, length) = (self.starts[at], self.lines[at].text.len());
                let own = range.start.max(start) - start..range.end.min(start + length) - start;
                if at >= first && own.start < own.end {
                    found[at - first].push((own, style));
                }
                at += 1;
            }
        }
        found
    }
}

/// By their order, and not by how long ago: what is old goes on for years.
fn ages(commits: &[BlamedCommit]) -> Vec<f32> {
    let mut times: Vec<_> = commits.iter().map(|it| it.time).collect();
    times.sort_unstable();
    times.dedup();
    let last = times.len().saturating_sub(1).max(1) as f32;
    let place = |time: Timestamp| times.binary_search(&time).unwrap_or(0) as f32 / last;
    commits.iter().map(|it| if times.len() == 1 { 1. } else { place(it.time) }).collect()
}

/// The name the kit knows a language by comes from how the file ends.
fn language(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if ["makefile", "gnumakefile"].contains(&&*name) {
        return "make".into();
    }
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("jsx" | "mjs" | "cjs") => "javascript",
        Some("mts" | "cts") => "typescript",
        Some("cc" | "cxx" | "hpp" | "hxx") => "cpp",
        Some("h") => "c",
        Some("htm") => "html",
        Some(extension) => extension,
        None => "text",
    }
    .to_owned()
}

impl FileView {
    /// From the first to the last, that start at 1.
    pub fn picked_lines(&self) -> Option<RangeInclusive<usize>> {
        let (from, to) = self.picked?;
        Some(from.min(to) + 1..=from.max(to) + 1)
    }

    /// The commit of the line that was picked last.
    pub(super) fn picked_commit(&self) -> Option<&BlamedCommit> {
        self.text.as_ref()?.commit_of(self.picked?.1)
    }

    fn is_picked(&self, line: usize) -> bool {
        self.picked_lines().is_some_and(|lines| lines.contains(&(line + 1)))
    }

    /// `from` is where a selection of many starts.
    pub fn pick(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.picked == Some((from, to)) {
            return;
        }
        let hash = |this: &Self| this.picked_commit().and_then(|it| it.hash.clone());
        let before = hash(self);
        self.picked = Some((from, to));
        if let Some(hash) = hash(self).filter(|hash| before.as_ref() != Some(hash)) {
            cx.emit(FileEvent::Commit(hash));
        }
        cx.notify();
    }

    fn press_line(&mut self, at: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        match (event.button, self.picked) {
            // The menu is about what is picked.
            (MouseButton::Right, _) if self.is_picked(at) => {}
            (MouseButton::Left, Some((from, _))) if event.modifiers.shift => {
                self.pick(from, at, cx)
            }
            _ => self.pick(at, at, cx),
        }
    }

    fn on_blame_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.text.as_ref().map_or(0, BlameText::len);
        let page = 20;
        let step = match event.keystroke.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -page,
            "pagedown" => page,
            "home" => isize::MIN,
            "end" => isize::MAX,
            "left" | "right" => {
                let by = if event.keystroke.key == "left" { -40. } else { 40. };
                cx.stop_propagation();
                return self.move_code(by, cx);
            }
            "enter" => {
                cx.stop_propagation();
                return self.show_lines(cx);
            }
            "backspace" => {
                cx.stop_propagation();
                return self.show_older(cx);
            }
            "escape" => {
                cx.stop_propagation();
                return cx.emit(FileEvent::Close);
            }
            _ => return,
        };
        cx.stop_propagation();
        if count == 0 {
            return;
        }
        let to = self.picked.map_or(0, |(_, to)| to.saturating_add_signed(step).min(count - 1));
        let from = self.picked.filter(|_| event.keystroke.modifiers.shift).map_or(to, |it| it.0);
        self.pick(from, to, cx);
        self.blame_scroll.scroll_to_item(to, ScrollStrategy::Nearest);
    }

    fn move_code(&mut self, by: f32, cx: &mut Context<Self>) {
        // About how wide a letter is: enough to know where to stop.
        let widest = self.text.as_ref().map_or(0., |text| text.longest as f32 * 8.);
        self.shift = (self.shift + by).clamp(0., (widest - 200.).max(0.));
        cx.notify();
    }

    fn render_line(
        &self,
        at: usize,
        is_first: bool,
        styles: Vec<(Range<usize>, HighlightStyle)>,
        now: Timestamp,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(text) = &self.text else { return div().h(ui(ROW)).into_any_element() };
        let (Some(line), Some(commit)) = (text.lines.get(at), text.commit_of(at)) else {
            return div().h(ui(ROW)).into_any_element();
        };
        let colors = colors(cx);
        let starts = at == 0 || text.lines[at - 1].commit != line.commit;
        let is_picked = self.is_picked(at);
        // The other lines of the same commit.
        let is_kin = !is_picked
            && self.picked.is_some_and(|(_, to)| {
                text.lines.get(to).is_some_and(|picked| picked.commit == line.commit)
            });
        let age = text.ages.get(line.commit).copied().unwrap_or(1.);
        let subject = match &commit.hash {
            Some(_) => SharedString::from(commit.subject.clone()),
            None => "Ainda sem commit".into(),
        };
        let digits = text.len().to_string().len().max(3) as f32;
        let gutter = div()
            .id(("blame", at))
            .flex_none()
            .w(ui(GUTTER))
            .h_full()
            .flex()
            .items_center()
            .gap(ui(6.))
            .pr(ui(10.))
            .border_r_1()
            .border_color(colors.border)
            .cursor_pointer()
            .child(div().flex_none().w(px(3.)).h_full().bg(colors.accent.opacity(0.2 + age * 0.8)))
            // Of a block that starts above what is in sight, the name still shows.
            .when(starts || is_first, |it| {
                it.when(commit.hash.is_some(), |it| {
                    it.child(avatar(&commit.author, &commit.email, 14., cx))
                })
                .child(div().flex_1().min_w_0().truncate().child(subject.clone()))
                .when(commit.hash.is_some(), |it| {
                    it.child(
                        div().flex_none().text_color(colors.secondary).child(ago(commit.time, now)),
                    )
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.focus_handle.focus(window, cx);
                    if let Some(block) = this.text.as_ref().map(|text| text.block(at)) {
                        this.pick(block.start, block.end.max(1) - 1, cx);
                    }
                }),
            );
        let code = StyledText::new(line.text.clone()).with_highlights(styles);
        div()
            .id(("line", at))
            .role(Role::Row)
            .aria_label(format!("Linha {}: {subject}", at + 1))
            .aria_selected(is_picked)
            .w_full()
            .h(ui(ROW))
            .flex()
            .items_center()
            .text_size(ui(12.))
            .when(is_kin, |row| row.bg(colors.hover))
            .when(is_picked, |row| row.bg(colors.selected))
            .when(starts && at > 0, |row| row.border_t_1().border_color(colors.border))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.press_line(at, event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.press_line(at, event, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let (Some(MouseButton::Left), Some((from, _))) =
                    (event.pressed_button, this.picked)
                {
                    this.pick(from, at, cx);
                }
            }))
            .child(gutter)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .overflow_hidden()
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(
                        div()
                            .flex_none()
                            .w(ui(digits * 8. + 14.))
                            .pr(ui(14.))
                            .text_right()
                            .text_color(colors.secondary)
                            .child((at + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(div().ml(px(-self.shift)).child(code)),
                    ),
            )
            .test_support()
            .into_any_element()
    }

    pub(super) fn render_blame(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.text.as_ref().map_or(0, BlameText::len);
        let this = cx.weak_entity();
        let list = uniform_list(
            "blame-lines",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let now = Timestamp::now();
                let styles = this.text.as_ref().map(|text| text.colors(range.clone(), cx));
                let styles = styles.unwrap_or_default().into_iter();
                let first = range.start;
                range
                    .zip(styles)
                    .map(|(at, styles)| this.render_line(at, at == first, styles, now, cx))
                    .collect::<Vec<_>>()
            }),
        );
        div()
            .id("blame")
            .role(Role::Table)
            .aria_label("Linhas do arquivo")
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .on_key_down(cx.listener(Self::on_blame_key))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                if delta.x != px(0.) {
                    this.move_code(-f32::from(delta.x), cx);
                }
            }))
            .child(list.track_scroll(&self.blame_scroll).size_full())
            .vertical_scrollbar(&self.blame_scroll)
            .context_menu(move |menu, _, cx| menu::of_lines(menu, &this, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(second: i64) -> BlamedCommit {
        BlamedCommit {
            hash: Some(second.to_string()),
            author: "Ana".into(),
            email: "ana@example.com".into(),
            time: Timestamp::from_second(second).unwrap(),
            subject: String::new(),
            before: None,
        }
    }

    fn text(commits: Vec<BlamedCommit>, lines: &[(usize, &str)]) -> BlameText {
        let line = |&(commit, text): &(usize, &str)| BlamedLine { commit, text: text.to_owned() };
        let lines = lines.iter().map(line).collect();
        BlameText::new(Blame::Lines { commits, lines }, Path::new("a.rs"))
    }

    #[test]
    fn a_block_is_what_came_together() {
        let commits = vec![commit(1), commit(2)];
        let text = text(commits, &[(0, "a"), (1, "b"), (1, "\tc"), (0, "d")]);
        assert_eq!((text.block(0), text.block(1), text.block(2)), (0..1, 1..3, 1..3));
        assert_eq!(text.block(3), 3..4);
        assert_eq!(text.lines[2].text, "    c");
    }

    #[test]
    fn the_newest_commit_is_the_strongest() {
        assert_eq!(ages(&[commit(5), commit(1), commit(900)]), [0.5, 0., 1.]);
        assert_eq!(ages(&[commit(5)]), [1.]);
    }

    #[test]
    fn without_lines_it_says_why() {
        assert!(BlameText::new(Blame::Binary, Path::new("a")).problem().is_some());
        assert!(text(vec![], &[]).problem().is_some());
        assert_eq!(text(vec![commit(1)], &[(0, "a")]).problem(), None);
    }

    #[test]
    fn languages_come_from_the_name() {
        assert_eq!(language(Path::new("src/a.RS")), "rs");
        assert_eq!(language(Path::new("Makefile")), "make");
        assert_eq!(language(Path::new("LICENSE")), "text");
    }
}
