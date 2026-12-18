# Local reviews: a branch reviewed like a pull request

A local review is a branch of a repository on this Mac, compared with a base branch and
reviewed with everything a pull request gets: the diff, the agent's chat and checks, the
Story, the diagrams, the tests and the system. There is no pull request behind it, so
**nothing about it is ever sent to GitHub**: no comment, no review, no approval. The draft
stays on this Mac; you save it for later or discard it.

## Identity and storage

Every part of Clúsia (the store, the daemon's locks and caches, the protocol, the app's tabs,
the CLI) is keyed by `PrRef { owner, repo, number }`. A local review is a `PrRef` too, with a
reserved owner:

    _local/<repo>#<n>        for example  _local/widgets#1000000001

- **`_local`** is an owner no GitHub account can have: GitHub logins never start with `_`. The
  parser already accepts it, so the ref travels through every message, file name
  (`_local~widgets~1000000001.json`) and screen unchanged. `PrRef::is_local()` is the one test
  that tells it apart.
- **`<repo>`** is the repository directory's name, with the characters a GitHub repository name
  cannot hold turned into `-` (`my repo` → `my-repo`). It is only a label: two clones named
  `widgets` get two different numbers.
- **`<n>`** comes from a counter that starts at 1 000 000 001 and never goes back. Clúsia pins
  commits in a repository under refs named by number alone (`refs/clusia/reviewed/pr-<n>`, the
  diagram and story refs), and the same repository is often the clone Clúsia uses for that
  repository's pull requests: numbers that high never meet a pull request's.

`local-reviews.json` in the data folder says what each ref stands for:

```json
{ "next": 1000000002,
  "entries": [ { "pr": "_local/widgets#1000000001", "repo": "/Users/octo/Repos/widgets",
                 "branch": "feature/login", "base": "main" } ] }
```

One branch of one repository is one review, whatever its base: naming the same branch again
with another base keeps its number and only changes the base. Everything else (the review file,
the cache, the agent's chat, the checks, the tests) is stored under the ref exactly as for a
pull request.

Why not a new type, such as an enum of a pull request or a branch? `PrRef` appears in more than
two thousand places across every crate. A new type would touch all of them for one new case,
and every file name and wire format with them. The reserved owner keeps the change to the few
places that must behave differently, and the provider refuses a local ref outright (below), so a
place that was missed fails safe instead of asking GitHub about `_local/widgets`.

## Base and head

- **Head**: the local branch `refs/heads/<branch>`, read again on every open.
- **Base**: `--base` when given: a local branch first, else a remote-tracking one such as
  `origin/main`. When none is named: the local copy of the remote's default branch
  (`origin/HEAD`, for example `main`), else that remote-tracking branch, else `main`, else
  `master`. A branch cannot be its own base.
- **The diff** is the one GitHub shows for a pull request: from the merge base of base and head
  to the head (`git diff -M <merge-base> <head>`), so commits that only the base has are not
  part of it. A file whose patch is over 512 KiB, or a binary, is listed without one.
- **Title**: the subject of the only commit, or the branch name when there are several.
  **Description**: the commits on the branch since the base, oldest first (at most 500).
  **Author**: the newest commit's author. There is no conversation and there are no checks.

The worktree is Clúsia's own detached checkout of the head, in the data folder, added from the
user's repository with `git worktree add --detach`, exactly as for a pull request's clone. The
user's checkout, its current branch and its working tree are never touched. Nothing is fetched:
the base is what the repository has now.

## When the branch moves

Opening the review again reads the branch again. A new head moves the draft with the same
deterministic relocation a pull request's new commits get, and a saved review with a draft
starts a revalidation round whose commit list comes from the repository (`git log old..new`).
There is no polling: a saved local review is not checked in the background (there is no pull
request to ask), so it moves when you open it.

## What is off, and what it says

| Where | What | Copy |
|---|---|---|
| Finalize | **Publish to GitHub** is disabled; **Save for later** and **Discard review** stay | Note: *This is a local review of a branch: nothing goes to GitHub. Save it for later or discard it.* Beside the button: *A local branch has no pull request — publishing is off* |
| Review header | No **View on GitHub**; the repository reads `widgets · local branch` and no number is shown | — |
| Daemon `Publish` | Refused with `invalid_state` | *This is a local review of a branch: it has no pull request, so nothing is published to GitHub. Save it for later or discard it* |
| Provider | Every call about a local ref fails with `LocalReview` before a request is built | *… is a local review: it has no pull request on GitHub* |
| What's new, conversation | Empty: they come from GitHub | — |

## CLI

    clusia open --branch <name> [--base <branch>] [<repository path>]

The path defaults to the current directory and may be any folder inside the repository. The
command prints the ref first (`_local/widgets#1000000001 · feature/login compared with main in
/Users/octo/Repos/widgets`), then opens the review like `clusia open owner/repo#123` and adds the
line `local branch feature/login against main: nothing is published to GitHub`. Every other
command takes the printed ref: `clusia ask _local/widgets#1000000001 "…"`, `clusia check …`,
`clusia tests …`, `clusia review comment …`. `clusia review publish` is refused.

It lives on `open` rather than as a new `review` subcommand because opening is what it does:
`clusia open` is already "start reviewing this", and `--branch` only changes where the change
comes from.

    clusia branches [<repository path>] [--json]

lists the branches to pick from, in the palette's order (below):

    ~/Repos/widgets · compared with main
    * main            5h ago · main checkout ~/Repos/widgets · Merge pull request #41 from octo/fix-cache
      feature/login   2h ago · ↑3 ↓1 · worktree ~/Repos/widgets-login · feat: keep the session across restarts
      feature/search  20h ago · ↑7 ↓2 · feat: search widgets by tag
    … and 9 more, the least recently committed
    Review one with: clusia open --branch <name> <path>

`*` is the branch checked out at the path given; `↑ahead ↓behind` counts commits against the
default branch. A branch checked out in one of Clúsia's own review checkouts says *Clúsia's review
checkout* rather than a worktree of yours. `--json` prints the daemon's list as it is.

## App

Type or paste a repository path (`/…` or `~/…`, any folder inside the repository) into the `+`
palette and it lists that repository's local branches at once, so you pick one instead of typing
it:

- **Order**: the branch checked out at that path first, then the branches checked out in one of
  your worktrees, then the rest by their last commit (newest first). The default branch, the
  base, is left out: it cannot be compared with itself.
- **Each row**: the branch name; its last commit's subject on one line, cut at the row's width
  (it is the repository's text, shown as plain text with control characters escaped); then its
  age, how far it is from the base (`↑3 ↓1 on main`) and where it is checked out (`checked out in
  ~/Repos/widgets-login`). The note on the right says *current branch*, *worktree*, *main
  checkout*, *Clúsia* (one of Clúsia's own review checkouts) or *local branch*.
- **The line above** says what the list holds: *15 local branches in ~/Repos/widgets, compared
  with main; type base...branch for another*, and, past 200 branches, how many of the least
  recent are not listed. While the daemon reads, it says *Reading the branches of …*; a path
  that is not in a repository says so there.
- **Typing more** after the path filters the rows by name (`~/Repos/widgets login`), an exact
  name first. When nothing matches, or some branches were left out of the list, the name as
  typed is offered last, as before.
- **Picking** a row (Enter or a click) opens it against the default branch: the daemon names
  the review (`AddLocalReview`) and the window opens it like any other. `~/Repos/widgets
  main...feature/login` still names another base and offers that one row.

A branch that does not exist comes back as a warning toast with the daemon's reason. A saved
local review shows in the palette's matches like any saved review.

The palette asks the daemon once per path typed (`ListLocalBranches`), and keeps the last answer;
`--demo --scene palette-branches` shows it with demo data.

## Protocol

- `AddLocalReview { path, branch, base? }` → `Reply::Local(LocalReview)`. `path` must be
  absolute. Refused with `bad_request` when the path is not in a repository, the branch or the
  base does not exist, no base can be found, or the branch is its own base.
- `ListLocalBranches { path }` → `Reply::Branches(LocalBranches)`: `repo` (the top level),
  `base` (the default branch, `None` when there is none), `branches` and `left_out`. Each
  `LocalBranch` has `name`, `sha`, `committed` (seconds), `subject`, `worktree` (absolute, when
  checked out), `main_checkout`, `clusia`, `current`, and `ahead`/`behind` against the base when
  git can count them (2.41 and later). The daemon reads them with `git for-each-ref refs/heads`
  and `git worktree list --porcelain`, sorts them as above and keeps 200. `path` must be
  absolute; `bad_request` when it is not in a repository.
- `OpenReview`, `PrepareWorktree`, `GetDiff`, `GetConversation` and the draft commands accept a
  local ref and read the repository instead of GitHub. An unknown local ref is `not_found` and
  says to name the branch again.

## Risks

- **The worktree is registered in the user's repository** (`git worktree list` shows it, and
  `.clusia/` is added to its `info/exclude`), as it is for any pull request reviewed from a
  user's clone. Publishing or discarding removes it.
- **Moving or deleting the repository** leaves the review unopenable (*… is gone; the local
  review cannot be read*); the stored draft stays until it is discarded.
- **A corrupt `local-reviews.json`** is set aside like any unreadable file, and its reviews can
  no longer be opened until their branches are named again (they get new numbers).
- **Tests share a cache per `owner/repo`**: two different repositories that are both named
  `widgets` share `_local/widgets`'s test cache.
- **The base is never fetched**: a stale local `main` gives a diff against that `main`. Naming
  `--base origin/main` compares with the last fetch instead.
- **Branch names with spaces or paths with spaces** cannot be typed into the palette (the CLI
  takes them).

## Follow-ups

- Offer the repositories under the configured roots in the palette, so the path need not be
  typed either.
- `--branch` on the other commands (`clusia ask --branch …`), so the long ref need not be copied.
- Show local reviews in Home with their branch and base, and a *Local* badge on their tab.
- Watch the branch (a file watcher on the ref, or a check on focus) instead of waiting for the
  next open.
- Forget a local review from `local-reviews.json` when it is published or discarded, and let a
  branch rename follow its review.
- "Run on main" and the system's base comparison read the base from the repository rather than
  fetching it from a remote.
