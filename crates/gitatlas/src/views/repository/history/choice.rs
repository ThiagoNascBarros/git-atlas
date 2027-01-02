//! Which commits are chosen: one, that is open, or several to do something with all of them.

use std::collections::{HashMap, HashSet};

use gpui_kit::{Context, KeyDownEvent, ScrollStrategy, Window, point};

use super::{
    HistoryEvent, HistoryView, Selection,
    labels::{Label, LabelKind},
};
use crate::{
    theme::ui_px,
    views::repository::{
        files::Reach,
        menu::{self, Menu, Request, Shortcut, Target},
    },
};

impl HistoryView {
    pub fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
        self.choose_only(&selection);
        self.open(selection, cx);
    }

    fn choose_only(&mut self, selection: &Selection) {
        self.anchor = match selection {
            Selection::Commit(hash) => Some(hash.clone()),
            Selection::Local => None,
        };
        self.chosen = self.anchor.iter().cloned().collect();
    }

    /// These commits were made again and have other hashes, so what is open is one of the new ones.
    pub fn follow(&mut self, commits: &HashMap<String, String>, cx: &mut Context<Self>) {
        if let Some(Selection::Commit(old)) = &self.selected
            && let Some(new) = commits.get(old)
        {
            self.select(Selection::Commit(new.clone()), cx);
        }
    }

    fn open(&mut self, selection: Selection, cx: &mut Context<Self>) {
        self.selected = Some(selection.clone());
        cx.emit(HistoryEvent::Select(selection));
        cx.notify();
    }

    /// Two commits, or one and the local changes, that are being compared.
    pub fn show_compared(&mut self, old: String, new: Option<String>, cx: &mut Context<Self>) {
        let open = match &new {
            None if self.local.is_some() => Selection::Local,
            new => Selection::Commit(new.as_ref().unwrap_or(&old).clone()),
        };
        self.other_of = None;
        self.anchor = Some(new.clone().unwrap_or_else(|| old.clone()));
        self.chosen = [old].into_iter().chain(new).collect();
        self.selected = Some(open);
        cx.notify();
    }

    /// While a comparison waits for a commit, the keyboard goes through the list without choosing any
    /// of them.
    pub fn wait_for_other(&mut self, of: Option<String>, cx: &mut Context<Self>) {
        self.other_of = of;
        cx.notify();
    }

    /// The color of the line where a commit is.
    pub fn lane_of(&self, hash: &str) -> Option<usize> {
        let index = self.commits.iter().position(|commit| commit.hash == hash)?;
        Some(self.rows.get(index)?.color)
    }

    /// The local changes or, without any, what is checked out. Nobody chose it.
    pub fn select_first(&mut self, cx: &mut Context<Self>) {
        let is_head = |labels: &Vec<Label>| labels.iter().any(|it| it.kind.is_checked_out());
        let head = self.labels.iter().find(|(_, labels)| is_head(labels)).map(|(hash, _)| hash);
        let index = match head {
            Some(head) => self.commits.iter().position(|it| it.hash == *head),
            // The graph may only have other branches.
            None => Some(0),
        };
        let row = if self.local.is_some() { Some(0) } else { index.map(|it| it + self.before()) };
        if let Some((row, selection)) = row.and_then(|row| Some((row, self.at(row)?))) {
            self.choose_only(&selection);
            self.selected = Some(selection.clone());
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
            cx.emit(HistoryEvent::Fall(selection));
            cx.notify();
        }
    }

    /// Selects a commit and brings it into sight. `false` when it is not in the list.
    pub fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.commits.iter().position(|commit| commit.hash == hash) else {
            return false;
        };
        self.select(Selection::Commit(hash.to_owned()), cx);
        self.scroll.scroll_to_item(index + self.before(), ScrollStrategy::Center);
        true
    }

    pub(super) fn is_chosen(&self, selection: &Selection) -> bool {
        match selection {
            Selection::Local => self.selected.as_ref() == Some(selection),
            Selection::Commit(hash) => self.chosen.contains(hash),
        }
    }

    /// A stash is not a commit of any branch, so it only goes alone.
    fn commit_at(&self, row: usize) -> Option<String> {
        let Some(Selection::Commit(hash)) = self.at(row) else { return None };
        let labels = self.labels.get(&hash).into_iter().flatten();
        let is_stash = labels.into_iter().any(|it| it.kind == LabelKind::Stash);
        (!is_stash).then_some(hash)
    }

    pub(super) fn pick(&mut self, row: usize, reach: Reach, cx: &mut Context<Self>) {
        let Some(selection) = self.at(row) else { return };
        let anchor = self.anchor.as_ref().and_then(|anchor| self.row_of(anchor));
        let anchor = anchor.filter(|row| self.commit_at(*row).is_some());
        let (Some(anchor), Some(hash)) = (anchor, self.commit_at(row)) else {
            return self.select(selection, cx);
        };
        match reach {
            Reach::Alone => self.select(selection, cx),
            Reach::Toggle if self.chosen.len() > 1 && self.chosen.remove(&hash) => {
                // What is open is always one of them.
                let is_open = self.selected.as_ref() == Some(&selection);
                let next = self.commits.iter().find(|it| self.chosen.contains(&it.hash));
                if is_open && let Some(hash) = next.map(|it| it.hash.clone()) {
                    self.anchor = Some(hash.clone());
                    self.open(Selection::Commit(hash), cx);
                }
                cx.notify();
            }
            Reach::Toggle => {
                self.anchor = Some(hash.clone());
                self.chosen.insert(hash);
                self.open(selection, cx);
            }
            Reach::UpTo => {
                let range = anchor.min(row)..=anchor.max(row);
                self.chosen = range.filter_map(|row| self.commit_at(row)).collect();
                self.open(selection, cx);
            }
        }
    }

    fn row_of(&self, hash: &str) -> Option<usize> {
        let index = self.commits.iter().position(|commit| commit.hash == hash)?;
        Some(index + self.before())
    }

    pub(super) fn selected_row(&self) -> Option<usize> {
        match self.selected.as_ref()? {
            Selection::Local => self.local.is_some().then_some(0),
            Selection::Commit(hash) => self.row_of(hash),
        }
    }

    /// What the menu of a row is about.
    pub(super) fn target(&self, selection: &Selection) -> Target {
        let Selection::Commit(hash) = selection else { return Target::Changes };
        if self.chosen.len() > 1 && self.chosen.contains(hash) {
            let commits = self.commits.iter().map(|it| &it.hash);
            return Target::Commits(
                commits.filter(|it| self.chosen.contains(*it)).cloned().collect(),
            );
        }
        let labels = self.labels.get(hash).into_iter().flatten();
        let stash = labels.map(|label| &label.target).find(|it| matches!(it, Target::Stash(_)));
        stash.cloned().unwrap_or_else(|| Target::Commit(hash.clone()))
    }

    /// Whether the shortcut does something with the selected row.
    pub(super) fn on_shortcut(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) -> bool {
        let Some(selection) = &self.selected else { return false };
        let target = self.target(selection);
        self.ask(shortcut, &target, cx)
    }

    /// The menu of the selected row, under it, as a right click would show.
    pub(super) fn open_menu(&mut self, cx: &mut Context<Self>) {
        let Some((selection, at)) = self.selected.as_ref().zip(self.selected_row()) else { return };
        let target = self.target(selection);
        let groups = menu::items(&target, &self.around);
        if groups.is_empty() {
            return;
        }
        let list = self.scroll.0.borrow().base_handle.clone();
        let bounds = list.bounds();
        let below = self.row_height() * (at + 1) as f32 + list.offset().y;
        let at = point(bounds.left() + ui_px(120., cx), bounds.top() + below);
        let menu = Menu {
            title: None,
            groups,
            at,
            keys: matches!(target, Target::Commit(_) | Target::Commits(_)),
        };
        self.has_menu = true;
        cx.emit(HistoryEvent::Ask(Request::Open(menu)));
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let page = 20;
        let step = match event.keystroke.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -page,
            "pagedown" => page,
            "home" => isize::MIN,
            "end" => isize::MAX,
            "enter" if self.other_of.is_some() => {
                cx.stop_propagation();
                if let Some(selection) = self.selected.clone() {
                    self.select(selection, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        let last = (self.commits.len() + self.before()).saturating_sub(1);
        let to = self.selected_row().map_or(0, |row| row.saturating_add_signed(step).min(last));
        let Some(selection) = self.at(to) else { return };
        if let Some(of) = self.other_of.clone() {
            self.chosen = HashSet::from([of]);
            if let Selection::Commit(hash) = &selection {
                self.chosen.insert(hash.clone());
            }
            self.selected = Some(selection);
            cx.notify();
        } else {
            let reach = if event.keystroke.modifiers.shift { Reach::UpTo } else { Reach::Alone };
            self.pick(to, reach, cx);
        }
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
    }
}
