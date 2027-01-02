# Changelog

## Unreleased

## 0.7.0 - 2027-01-02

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
- What a pull with conflicts told leaves the screen when the merge ends, here or in the terminal, and a second one takes
  the place of the first (Atlas-035)

## 0.6.0 - 2026-12-29

- Takes a branch to the top of another, of a tag or of a commit. Before it starts, shows the commits that are made again,
  warns about the ones that were sent, and keeps the local changes until the end. Undone in a single go (Atlas-036)
- Arranges the commits of a rebase before it starts: keep, reword, join, discard and change the order, dragging or with
  the keyboard, with a preview of the result beside them (Atlas-037)
- Solves conflicts and compares files in other programs: the one in `merge.tool` and `diff.tool` of Git, Meld, KDiff3,
  VS Code, Olaria or a command of the user, chosen in the settings (Atlas-038)
- Writes the message of an old commit again, joins commits that come one after the other and divides a commit in two, by
  file or by part of a file. The files in the folder and the local changes stay as they are, and each one is undone in a
  single go (Atlas-039)
- A branch dragged over another can also be taken to the top of it (Atlas-039)

## 0.5.0 - 2026-12-29

- Fetches, pulls and sends, with the progress in the status bar and a way to stop. Pulls a branch while on another one,
  or all of them at once, and going back works as with the rest (Atlas-030)
- When the two sides have commits, joins them with a merge, puts the local ones on top or only goes forward, as Git is
  configured or as the user picks (Atlas-030)
- When the server refuses a branch, offers to pull first or to force it, after showing the commits that would leave the
  server and only while nobody sent anything newer (Atlas-030)
- Sends to the fork when Git is configured that way, and pulls the first commits of a server that had none (Atlas-030)
- Enter in the message of a stash puts the changes away also with "Reduzir movimento" on. Before, it only closed the
  window (Atlas-030)
- Asks for the user and the password or token, for the passphrase of an SSH key and whether to trust a new server, in a
  window of its own. What is typed only goes to Git or SSH, and Git keeps a password only when asked to (Atlas-031)
- Clones a repository, with the progress and a way to stop, all of it or only the last commits, and creates one with the
  files to ignore, a license and the name of the first branch (Atlas-029)
- Shows the servers of a repository, tests whether they answer, and adds, changes and removes them, with a way back. A
  fetch can forget the branches that left the server (Atlas-032)
- The password or the key in the address of a server is not shown and goes to no file of the app, and what the app writes
  about a repository is only for the user to read (Atlas-032)
- With several servers, a fetch goes on after one that fails and tells which one it was (Atlas-032)
- A copy that only missed its files, as when Git LFS is not installed, stays and opens (Atlas-029)
- The arrows go around the commits as soon as a repository opens (Atlas-029)
- Looks for news in the servers every 5 or 15 minutes, or never. It never asks for a password, gives way to what the
  user asks for and stops when the server refuses it, without stopping the other servers (Atlas-033)
- Accounts of GitHub, GitLab and Bitbucket by SSH: creates the key, helps to send the public part, shows what changes in
  `~/.ssh/config` and keeps a copy of it, and tests the connection. The key can be changed and the account disconnected.
  The private key never leaves the computer, and a new one only goes to `~/.ssh/config` after it gets in (Atlas-076)
- Makes a commit and sends it in one go, with "Confirmar e enviar" or Ctrl+Shift+Enter. When the server refuses it, the
  commit stays and the way out is the same as with any other push (Atlas-079)
- What kept a commit from being made leaves the screen when the commit is made (Atlas-079)

## 0.4.0 - 2026-12-29

- Switches to branches, remote branches, tags and commits, from the menu, with two clicks or with Enter. Changes in the
  way are put away, taken along or left alone, as the user picks (Atlas-022)
- Creates branches from the toolbar or from any place in the history, renames them and deletes them here and on the
  remote, always with a way back (Atlas-022)
- A menu with the right button on every branch, tag, stash and commit, and on the local changes (Atlas-022)
- Says what is only in this computer, what is only on the remote and how far apart the two are, in the panel, in the
  graph and in the status bar (Atlas-022)
- A new commit panel: only what was not committed yet, the size of the title and of the description always in sight and
  with a limit, the types of Conventional Commits explained, and what is needed now and then in a menu of tools
  (Atlas-078)
- The message of a commit in its own box, with who helped beside the author and the rest under "Mais detalhes", and
  always a way back to what was not committed (Atlas-078)
- Icons only move in the toolbar (Atlas-078)
- Solves conflicts with the two sides, the base and the result on screen: by block, by line or writing. What was solved
  in part is kept for later without touching the repository, and files deleted on one side or that are not text are a
  choice of the whole file (Atlas-034)
- Goes on with a merge, a rebase, a cherry-pick or a revert that stopped, also when it started in the terminal: a strip
  tells the operation and the step, with buttons to go on, skip the commit or abort. What started here is undone in a
  single go once it ends (Atlas-035)
- Messages show up at the bottom of the window, away from the buttons (Atlas-035)
- Joins a branch with another from its menu: says which files will have conflicts before anything changes, and makes a
  merge commit, a single commit or only moves forward (Atlas-023)
- A branch dragged over another opens a menu with what can be done with the two: join them or only move forward. The same
  is in the menu of each branch, in the new "Mesclar" button and on the keyboard, where Shift+F10 opens the menu of the
  selected row (Atlas-024)
- Applies commits to the branch and reverts them, one or several chosen with Ctrl or Shift. What would change nothing is
  left out, and conflicts are solved as in a merge (Atlas-025)
- Takes the branch back to a commit: the commits after it are ready again, become changes or leave the files too, which
  asks first and can be undone (Atlas-025)
- Makes tags, with or without a message, from any commit, the toolbar or Ctrl+Shift+T. Sends them to the server and
  deletes them here and there (Atlas-026)
- Compares two branches, tags or commits, or a commit with the files as they are now: the commits that only one side has
  and the files that are different, one click away from the lines (Atlas-027)
- Git Flow from the toolbar and from the menu of a branch: starts features, releases and hotfixes with the next number
  already written, and finishes them with every step in sight, the tag of the version included. All of it is undone in a
  single go. The names are the ones of the `git-flow` tool and can be changed (Atlas-028)
- The README starts with how to install the app, in three steps. Building it is now in CONTRIBUTING (Atlas-077)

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
