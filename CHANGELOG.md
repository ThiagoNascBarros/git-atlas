# Changelog

## Unreleased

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
- Asks for the user and the password or token, for the passphrase of an SSH key and whether to trust a new server, in a
  window of its own. What is typed only goes to Git or SSH, and Git keeps a password only when asked to (Atlas-031)
- Clones a repository, with the progress and a way to stop, all of it or only the last commits, and creates one with the
  files to ignore, a license and the name of the first branch (Atlas-029)
- Shows the servers of a repository, tests whether they answer, and adds, changes and removes them, with a way back. A
  fetch can forget the branches that left the server (Atlas-032)
- Looks for news in the servers every 5 or 15 minutes, or never. It never asks for a password, gives way to what the
  user asks for and stops when the server refuses it (Atlas-033)
- Accounts of GitHub, GitLab and Bitbucket by SSH: creates the key, helps to send the public part, shows what changes in
  `~/.ssh/config` and keeps a copy of it, and tests the connection. The key can be changed and the account disconnected.
  The private key never leaves the computer (Atlas-076)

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
