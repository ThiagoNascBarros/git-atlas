# Changelog

## Unreleased

- History and blame of a file, following it through its old names: who wrote each line next to the code, the way back to
  older revisions, and the history of only the chosen lines (Atlas-040)
- The graph can have only some branches, or leave out branches, servers and tags, and branches can stay on top of the
  list. Each repository keeps its choice (Atlas-041)
- Signed commits show whether the signature matches and whose key it is. When Git cannot sign, the reason comes with
  what to do about it, and that commit can go without a signature (Atlas-045)
- Shows what a hook says while a commit waits for it, with a way to stop it. When a hook says no, all of its answer shows,
  and going without hooks is a choice for that commit only (Atlas-046)
- The reflog of what is checked out and of each branch, in plain words, marking the commits that no branch has any more
  and making a branch from any of them (Atlas-047)
- Looks for the commit that brought an error, one test at a time: marks good and bad ones in the graph, says how many
  tests are left, points at the culprit and goes back to the branch. Each step can be undone (Atlas-048)
- Works in more than one folder of the same repository: lists the worktrees with their branch and how many files changed,
  makes one for a branch that exists or for a new one, opens it in a tab and, before removing it, shows what would be
  lost. Nothing moves or deletes a branch that another folder has open (Atlas-042)
- Submodules in the panel, with how far each one is from the commit that the project uses and which commits make the
  difference. Adds, starts, updates and removes them, opens them in a tab, and never leaves behind changes or commits
  that nothing else has without asking (Atlas-043)
- Git LFS: lists what goes to it, with how many files and how much, starts and stops tracking patterns, and downloads
  and sends the content with the progress and a way to stop. Says so when the program is missing (Atlas-044)
- Switches to branches, remote branches, tags and commits, from the menu, with two clicks or with Enter. Changes in the
  way are put away, taken along or left alone, as the user picks (Atlas-022)
- Creates branches from the toolbar or from any place in the history, renames them and deletes them here and on the
  remote, always with a way back (Atlas-022)
- A menu with the right button on every branch, tag, stash and commit, and on the local changes (Atlas-022)
- Says what is only in this computer, what is only on the remote and how far apart the two are, in the panel, in the
  graph and in the status bar (Atlas-022)
- Fetches, pulls and sends, with the progress in the status bar and a way to stop. Pulls a branch while on another one,
  or all of them at once, and going back works as with the rest (Atlas-030)
- When the two sides have commits, joins them with a merge, puts the local ones on top or only goes forward, as Git is
  configured or as the user picks (Atlas-030)
- When the server refuses a branch, offers to pull first or to force it, after showing the commits that would leave the
  server and only while nobody sent anything newer (Atlas-030)

## 0.3.0 - 2026-12-28

- Engine for what changes a repository: one write at a time, a journal of the exact commands, errors with a stable
  code, and the way back from each action (Atlas-013)
- Puts files in the next commit and takes them out: one, several with Ctrl, Shift or Space, a folder or all of them.
  Files with conflicts are marked as solved one at a time (Atlas-014)
- Puts only a block or some lines of a file in the next commit, and takes them out, keeping Windows line endings and
  files without a line break at the end (Atlas-015)
- Makes commits, with a title, a description and who helped, and corrects the last one. The message stays while looking
  at other things (Atlas-016)
- Discards files, blocks or lines without asking, with a copy kept first and a way to bring them back (Atlas-017)
- Undoes and redoes what was done in the repository, and shows the journal with the exact commands (Atlas-018)
- Puts changes away with a message, all of them or only the selected files, and brings them back, with the stashes in
  the panel and in the graph (Atlas-019)
- Ignores files, extensions or folders, stops tracking what should not be there, and edits the `.gitignore` (Atlas-020)
- Starts messages from the `commit.template`, from templates that each repository keeps and with the types of Conventional Commits (Atlas-021)

## 0.2.0 - 2026-12-28

- The history as a graph with every branch, remote branch and tag, and the local changes on top (Atlas-006)
- Side panel with the local changes and the selected commit: message, author, date, hash to copy, parents to go
  to and the files, as a list or by folder (Atlas-007)
- What changed in a file, in one column or side by side, with the changed words marked and syntax colors. Images,
  binaries and huge files have their own way (Atlas-008)
- Panel with every branch, remote branch and tag, in groups that close, with a filter and how far each branch is
  from its server. A click goes to the commit (Atlas-009)
- Commit search by message, author, hash, file and date, with what it finds marked in the graph, from the field on
  the toolbar or with Ctrl+K (Atlas-010)
- What another program does to the repository shows up by itself, without losing the selection or the place in the
  list, and only what changed is read again (Atlas-011)
- Each author has a circle with their initial and a color, in the graph and in the commit. Settings can allow photos
  from Gravatar and GitHub, which stay on the disk (Atlas-012)

## 0.1.0 - 2026-12-28

- The window opens in the light or dark theme of the system and says which Git is installed
- Three columns with panels that can be resized and remember their size, a toolbar, a status bar and a
  switch between the light and dark themes (Atlas-002)
- Opens a repository from a folder, from the recent ones or with `gitatlas <path>`. The recent ones show
  their branch and what changed, and can be searched, pinned and removed (Atlas-003)
- One tab for each open repository, with the last session back on start. A repository that is gone does not
  stop the others (Atlas-004)
- Settings screen: theme, which Git to use, and what a problem report needs (Atlas-074)
- The icon of each button moves the way of what it does. Settings can turn it off (Atlas-075)
- `.deb` package for Ubuntu and Debian, with the icon and the menu entry, published for each version (Atlas-005)
