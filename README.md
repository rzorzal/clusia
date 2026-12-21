<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/clusia-mark-dark.svg">
    <img src="docs/assets/brand/clusia-mark.svg" alt="Clúsia" width="112">
  </picture>
</p>

<h1 align="center">Clúsia</h1>
<p align="center"><b>PR Reviews for Humans</b></p>

Clúsia is a macOS app for reviewing pull requests carefully, with your own AI tools at your side. It is free and open source.

- **A review you control.** Open a pull request in a local worktree. Write comments on the diff and keep them as a draft that follows the code when the author pushes again. Publish everything as one GitHub review when you are ready.
- **Your harness, your models.** Claude Code, Codex or a command of your own helps with diagrams, security notes, audits and tests (coming in the next sub-projects). Nothing is sent anywhere you did not choose.
- **Always at hand.** A menu bar popover shows what is waiting for you, which saved reviews went stale and how your review activity looks over the last weeks.

> **Status:** the daemon, the GitHub sync, the review engine, the CLI, the menu bar tray, the main window, notifications and the one-command install work today. The agent and the harness come next. Progress is tracked on the [project board](https://github.com/users/rzorzal/projects/1).

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash
```

The script:

- downloads the prebuilt binaries of the latest [release](https://github.com/rzorzal/clusia/releases) (Apple silicon and Intel in one download) and checks them against the release's `SHA256SUMS`;
- runs `clusia install`, which puts **Clusia.app** in `/Applications` (or `~/Applications`), registers the background service to start at login, and links `clusia` into `/usr/local/bin` (or `~/.local/bin`);
- opens the app.

The binaries are signed ad hoc, not with an Apple Developer ID. So that Gatekeeper lets them run, the script removes the `com.apple.quarantine` attribute from the files it has just downloaded and verified, and from nothing else. Before the first release, or with `--from-source`, it builds Clúsia instead: with [Homebrew](https://brew.sh) when you have it, otherwise directly with Rust (installing the Xcode command line tools and Rust first if they are missing).

**Requirements:** macOS 13 or later on Apple silicon or Intel. A build from source takes about 5 minutes and about 2 GB of free disk. The script never uses `sudo`. `clusia doctor` checks the install afterwards and says how to fix what it finds.

**Updating:** run the same command again. It replaces the app and keeps your settings and the notification permission.

| Option | Environment | What it does |
|---|---|---|
| `--dry-run` | `CLUSIA_DRY_RUN` | Prints every step and changes nothing |
| `--from-source` | `CLUSIA_FROM_SOURCE` | Builds from source instead of downloading the release |
| `--no-brew` | `CLUSIA_NO_BREW` | Builds from source directly, even when Homebrew is installed |
| `--no-open` | `CLUSIA_NO_OPEN` | Does not open the app at the end |
| `--ref REF` | `CLUSIA_REF` | Builds a branch or tag instead of `main` |

Through the pipe, pass options after `bash -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash -s -- --no-brew
```

**Homebrew by hand:** the formula installs the release binaries (add `--HEAD` to build `main` instead), then `clusia install` finishes the job:

```sh
brew install rzorzal/clusia/clusia        # or: brew install --HEAD rzorzal/clusia/clusia
clusia install --from "$(brew --prefix clusia)/libexec/bin"
```

**Read the script first:**

```sh
curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh -o install.sh
less install.sh
bash install.sh
```

**From a clone** of this repository (you need Git and the Rust toolchain pinned in `rust-toolchain.toml`):

```sh
cargo run --release -p clusia -- install
```

`clusia install --dry-run` shows what it would do.

## First steps

1. Open **Clusia.app**. The menu bar tray, the background service and the window come up. A few seconds later macOS asks to allow notifications; choose **Allow**.
2. Sign in to GitHub: the window uses your `gh` login, or run `clusia auth login` and give it a personal access token on stdin.
3. On a new machine the window opens on a short first run: connect GitHub, point Clúsia at the folders with your clones, and see which AI harness is installed. Press **Continue**.
4. Open a pull request from the tray, from Home, or with `clusia open owner/repo#123`.
5. Click a line to comment (Shift-click for a range) and reply to or resolve threads. Comments are rich text, with a toolbar, emoji, GIFs (add a Giphy key in Config › Media) and a preview of what GitHub will show.
6. Press **Finalize review**. Everything goes to GitHub as one review; nothing is posted before that. Closing a tab or the window with an unpublished draft asks first.

<p align="center"><img src="docs/assets/sp1-m5b-review-light.png" alt="The Clúsia review screen: PR header, sections, a syntax-highlighted diff with a thread and a draft comment, and the draft panel" width="720"></p>

**What is waiting for you.** Home's and the tray's **Assigned** list starts with the pull requests whose review is requested from you or from a team of yours, the most recently requested first (sort **Requested**, the default; **Updated**, **Oldest**, **Repository** and **Number** are still a click away). Drafts come after the others. Then come two kinds of pull requests to follow up, open and updated in the last 14 days: the ones requested from a team of yours that GitHub handed to a teammate (*team · core*), and the ones you reviewed whose request is gone (*you approved*, *you requested changes*, *you commented*), with **new commits** when the author pushed after your review. The header's *N pull requests are waiting for you* counts the requests only, and the card reads *7 requested · 2 to follow up*. Config › Git server › **Team review requests** turns the team hand-offs off. A repository chip or the filter shows in the card header (*3 of 9 · site*) with **Show all** to clear both. This costs one GraphQL query per sync (request times, team hand-offs and your recent reviews), plus one for your teams once per sign-in; your teams need the `read:org` scope, without which only public team memberships count.

**Your review activity.** Home's heatmap counts every review you submitted on GitHub over the last 6 months, wherever you wrote it: days with a review published with Clúsia are full green, days whose reviews were all done elsewhere a lighter green, and hovering a day reads like *Dec 12 · 3 reviews · 2 via Clúsia*. **Reviews this week** shows the total with Clúsia's share beneath, the line under the heatmap gives Clúsia's share over the 6 months, and **Average time to review** stays Clúsia's own (only Clúsia knows when you first opened a review). The history is one read-only GraphQL query (your `contributionsCollection`'s pull request reviews) made after a sync at most every 15 minutes, or every poll interval when that is longer, and kept in `review_history.json`; nothing is written to GitHub and no marker is added to your reviews. A review counts as *via Clúsia* when its URL matches one Clúsia published. Until the history arrives (first sync, offline or signed out) Home shows Clúsia's own reviews, as before. `clusia activity` prints the same split.

<p align="center"><img src="docs/assets/sp1-m4-popover.png" alt="The Clúsia menu bar popover in light and dark mode: activity heatmap, counters, search, repository chips and paginated pull request lists" width="640"></p>

## Everyday commands

Commands that talk to the daemon start it when it is not running; `daemon status`, `daemon stop`, `install` and `uninstall` do not. `clusia --help` lists the rest (`sync`, `worktree`, `activity`, `review status|note|edit|rm|close|discard`). Add `--json` for machine-readable output.

| Command | What it does |
|---|---|
| `clusia auth status` / `login` / `logout` | Show which token is used, store one in the Keychain (read from stdin), or remove it |
| `clusia prs [--assigned] [--mine]` | List pull requests where your review is requested (newest request first, drafts last), the ones you reviewed or your team handed to a teammate, and the ones you opened |
| `clusia open owner/repo#123` | Refresh, prepare the worktree and show what is new (a pull request URL works too) |
| `clusia open --branch feature/login [--base main] [path]` | Review a branch of a repository on this Mac as if it were a pull request (the current directory when no path is given; the base defaults to the repository's default branch). It prints a ref such as `_local/widgets#1000000001` that the other commands take. Nothing about it is sent to GitHub and it is never published; see [`docs/local-review.md`](docs/local-review.md). In the app, type a repository path into the `+` palette (`~/Repos/widgets`): it lists the branches, the current one and those checked out in a worktree first, and more typing filters them |
| `clusia branches [path]` | List the local branches of a repository to pick one for `clusia open --branch`: the current one (`*`), then those checked out in a worktree (with where), then the rest by last commit, each with its age, how far it is from the default branch and its last subject. `--json` for scripts |
| `clusia review comment owner/repo#123 src/lib.rs:42 "text"` | Add a line comment (`path:line` or `path:start-end`) to the draft |
| `clusia review publish owner/repo#123 --verdict approve` | Publish the draft as one review (`approve`, `request-changes`, `comment` or `close`) |
| `clusia ask owner/repo#123 "Is the lock needed?"` | Ask the review's agent; the answer streams, and suggested comments are listed at the end (`file:line  text`). Ctrl-C only detaches: the turn keeps running in the daemon, and `clusia agent stop owner/repo#123` stops it. When the agent needs permission, a terminal asks `[o]nce / [r]eview / [d]eny` (Enter denies; anything typed in the first 300 ms after the question appears is ignored and the question is asked again, so a key aimed at something else never answers it). Ctrl-C at the question only detaches, like anywhere else: the request keeps waiting for the window and is denied when its time ends; without a terminal the request waits for the window or the notification |
| `clusia check owner/repo#123 [--security\|--audit]` | Run the security check, the audit or both on a review and print the findings as `HIGH  client/http.rs:52  title` (grouped by area for the audit). The exit code is 0 when the run finished, even with findings |
| `clusia diagrams owner/repo#123 [--draw]` | List the diagrams of the latest version of a review, one line each as `key  kind  title  state`, then who drew it and from which commit (and a line when the pull request has new commits since). `--draw` asks your agent to plan and draw them and follows the progress on stderr; Ctrl-C stops it, and the exit code is 1 when a diagram failed. With `--json` it prints `{"version": …, "stale": …}`. The 3D entry is listed as `keywords` with `ready · N families · M places` (singular for one), and `--json` includes its map. |
| `clusia story owner/repo#123 [--write]` | List the steps of a review's Story, one line each, then `Written by <agent> from commit <sha7>` or `Static order` (the order Clúsia works out itself, callees first, before an agent has written anything). `--write` asks your agent to write it and follows the progress on stderr; Ctrl-C stops it. With `--json` it prints the Story, its versions and the head of the pull request. |
| `clusia calls owner/repo#123 [function] [--depth N]` | Print the call graph of a changed function (the first changed one when none is named) level by level, as `↑3  auth_middleware  not touched`, then `●  TokenStore::refresh`, then `↓1  …`; depth 1 to 5, default from `diff.calls_depth`. With `--json` it prints the graph. |
| `clusia revalidate owner/repo#123 [--again]` | Check the draft comments of a saved review against its new commits now and print one line per comment (a round that already finished is printed as it is; `--again` runs it once more): `KEPT`, `MOVED`, `OBSOLETE`, `REWORD` or `NOT CHECKED`, then `file:line` and the text. Nothing in the draft changes: you decide in the window. The exit code is 0 when the round finished |
| `clusia tests owner/repo#123 [--generate] [--setup [--yes]] [--list] [--run [--all\|--near\|--one NAME]]` | The tests of a review. Alone it prints the environment (`Docker · Colima · running`, or `No container engine · local sandbox`), where the setup stands and the last run. `--generate` asks your agent for the recipe (one turn); `--setup` shows the plan with every command and asks before anything runs; `--list` lists the tests; `--run` runs them all, the ones near the change or one, printing `PASS  name  12 ms` per test and ending with `3 passed, 1 failed, 0 skipped in 4.2 s (container · Colima)`. The exit code is the run's: 0 when every test passed, the test command's own code when one failed, 124 when it ran past its limit, 130 when you stopped it. Ctrl-C stops the run |
| `clusia agent log owner/repo#123` / `agent stop owner/repo#123` | Replay the chat of a review, or stop the turn the agent is running |
| `clusia config get <key>` / `set <key> <value>` | Read or change one setting, for example `github.poll_interval_secs` |
| `clusia daemon status` / `stop` | Show whether the daemon runs, or stop it |
| `clusia install` / `uninstall` | Put the app, the login agent and the `clusia` link in place, or remove them |

## Agent

Clúsia can talk to **your own Claude Code, Codex or a command of your own** about the pull request you are reviewing. Install one and sign in (run `claude` once in a terminal, or `codex login`; a custom command signs in however it likes); Config › Harness shows where Clúsia found it, lets you pick which one to use, and tests it.

- **A chat per review.** Open the **Agent** tab in the right column of the review (⌘\ hides the column; the **Draft** tab is one click away). When you open a review, the agent starts a session and writes a summary; ask it anything after that. The session belongs to the review: close the window and open the review again and the conversation goes on. Publishing or discarding the review ends the session; the chat log stays in the data folder.
- **It reads, you decide.** The agent reads and searches the review's worktree. When it wants to do anything else (run a command, edit or write a file) Clúsia asks you with a **modal** that shows the exact command or path, the reason the agent gave, where it runs and a countdown: **Deny**, **Allow `cargo test …` for this review** (every command that starts with `cargo test`, nothing wider) or **Allow once**. Esc denies; Enter allows once. If you are not looking at the window, a notification (it ignores Do not disturb, because the request expires) opens it on the question, and `clusia ask` asks at the terminal. **No answer means deny**: after the time in Config › Harness (2 minutes by default) the request is denied and the chat says so, and so is everything pending when you press Stop, the turn ends, or you publish, discard or quit. With the sandbox on (the default), the agent cannot write outside the review's worktree, and a request that points outside it is refused without asking. What you allowed for the review is listed under **Allowed for this review** in the chat footer; the **×** takes a rule back, and the rules end with the review. If you also allow what your Claude Code settings already allow (a switch in Config › Harness, on by default), those rules apply, and your own `deny` rules still win. Clúsia never passes a bypass flag, never gives the agent your GitHub token, and turns your Claude Code hooks off for these turns. The agent never writes to git or GitHub; only you publish.
- **What "for this review" can cover.** Only one simple command at a time (no `;`, `|`, `&&`, redirects or substitutions) from a short list of build, test, format and read-only git commands, each with its subcommand: for example `cargo test`, `cargo build`, `npm test`, `go test`, `pytest`, `git status`, `git diff`, `git add`, `mkdir` and `touch`. Anything else gets **Allow once** only, and so does a command whose arguments point outside the worktree. File tools (edit, write) can be allowed for paths inside the worktree.
- **The limits.** A build or a test runs the repository's own code, and the agent may have edited that code, so allowing `cargo test` for a review lets that code run. The check on a command's arguments only sees paths written in the command: it does not follow symlinks inside the worktree, and it does not see paths a program reads from its own config or environment. The sandbox, on by default, is the boundary that keeps commands inside the worktree; turning it off means an allowed build can write elsewhere. With the sandbox off, an allowed command can also act through Clúsia: it runs as you and can reach Clúsia's socket, so it could answer its own requests, add or revoke rules, change the draft or publish with your GitHub account. Turn the sandbox off only for a pull request whose code you trust. If you also allow what your Claude Code settings allow, the commands your own `sandbox.excludedCommands` lists still run outside the sandbox, even though the modal says it is on.
- **A sandbox.** Commands run in a sandbox by default: no network, and writes only in the review's worktree. The agent cannot step out of it: a command it asks to run outside the sandbox is refused without asking you, and no rule allows it. The modal says which one it is; a switch in Config › Harness turns it off, and then the modal says `network allowed · can write outside the worktree`, and Config › Harness warns that an allowed command can then act through Clúsia as you. The setting applies from the next turn; a running turn keeps the one it started with.
- **Suggested comments.** The agent can suggest a comment on a line. It stays a card in the chat until you click: **Accept into draft** adds it to your draft, **Edit** opens the composer in the diff first, **Dismiss** removes it for good. Click a line and **Ask the agent about this line** to start a question about it.
- **Security and audits.** When a review opens, your Claude Code also checks the change for security problems and audits it area by area: Correctness, Concurrency, Error handling, Performance, Tests, and Docs and changelog. Each check is one more Claude Code turn on your account, run in a session forked from the review's session (so it knows what the agent already read, and your chat stays free to answer meanwhile). At most 2 checks run at once across all your reviews; the rest show *Waiting for another check*, and a check stops at the time in Config › Harness (10 minutes by default). Each finding proposes a review comment, and nothing joins the draft until you click: **Add to draft** (or **Accept into draft**) adds it with a *from Security* or *from Audit* mark, **Edit first** opens the composer with the proposal, **Dismiss** removes it for good, and **Show in diff** jumps to the line. A finding on a line the pull request did not change becomes a general comment. A clean result says *Claude Code found no security issues in 7 files*; it never says the change is safe. An area the agent did not answer for reads *Not checked*, never *ok*, and a result for an older commit reads *Checked an older commit* with **Check again**. The text of a finding comes from an agent that has read the pull request's own content, so treat it as a suggestion to verify, not as a verdict. Config › Harness has three boxes under *When I open a review* (**Summarize it**, **Check security**, **Audit the change**); a check that is off shows **Run…** in its tab. The audit areas can be switched off, and you can add your own area with a name and an instruction of up to 500 characters; the instruction is only text for the prompt.
- **Diagrams of a change.** The **Diagrams** tab draws up to eight diagrams that explain the pull request, chosen by your agent from eight kinds: Flow, Graph, Sequence, Entity–relationship, Use cases, Data flow, States and Classes. Turn on **Draw diagrams** in Config › Harness › *When I open a review* to draw them when a review opens, or click **Draw diagrams** in the tab (or run `clusia diagrams owner/repo#123 --draw`). Drawing is two steps, and each step is one more turn on your account run in a session forked from the review's, so your chat stays free: a plan turn picks the diagrams, then one turn draws each of them, one at a time, sharing the queue of the checks. A diagram that fails shows why and has **Retry**; **Stop** ends the run and leaves what was not drawn as *Not drawn*. Clúsia checks every drawing (ids, caps, code links that are files of the pull request), lays it out itself with arrows that only run horizontally or vertically, and draws it with zoom (25–200 %, ⌘ + scroll or − and +), pan (drag or scroll) and ⌘0 to fit. A click on a box (or Tab and Enter) opens its code at the commit it was drawn from, starting on the box's first line, with the box's lines that the pull request adds tinted; **Add to draft** puts your comment into the draft as a comment on those lines when they are in the change, and as a general comment that names `path:lines` when they are not. **Open in diff** goes to the file and its line. Each drawing is kept with its commit as a version: **◀ Version n of m ▶** steps through them, and **Show changes since version n−1** marks what was added, changed and removed. A new commit never redraws on its own: the footer offers **Redraw for the new commit**, and when your saved review's draft is revalidated, its screen says whether the diagrams are out of date and offers **Redraw diagrams**. Publishing or discarding the review deletes the drawings. Every draw also adds **Where the words live**, a 3D view at the end of the list: your agent picks the words this change adds or touches and their kin, groups them into families, names the use cases and three axes; Clúsia then finds every place those words appear in the repository at that commit (a whole-word search of the commit, up to 2 000 places per word and 20 000 in all, within 10 seconds) and your agent places files and functions on the axes. Each place is a point (◆ declared, ● used, ◉ many uses in one file, with a green ring when this change touches it, coloured by word family); use cases are named clouds. Drag to turn, scroll or pinch to zoom, hover to see what matched, click to read the code and **Comment on this line** (a place outside the diff goes to the review body, as a diagram box does). Click a use case's pill or its name to focus it, click empty space to let go; filter by family, use case or *Only what the PR changed*; **3D · X × Y · X × Z · Z × Y** switches to flat projections. Keyboard: Tab walks the points (changed first), Enter opens the card, Esc closes it, arrows turn, + − zoom, 0 resets, 1–4 pick the view. Turn it off with Config › Harness › **3D keyword view**; maps already drawn still show.
- **Story and Calls.** The **Diff** switch (Unified, Split, Story, Calls) is on the section row and remembers the last one you used. **Story** lists the steps in reading order, callees first, shown at once from tree-sitter; then your agent writes the words, the use cases and any reordering in one more forked turn when the Story opens (Config › Harness › **Write the story when I open Story** turns that off, and the static Story then shows **Write the story**). Each hunk has a read mark, each step has **Comment on this step**, and a new commit keeps the old Story with **Rewrite**; every rewrite is a version, and **Show changes since version n−1** marks what changed. **Calls** shows a changed function with its callers above and its callees below, up to depth 3 (1–5), including code the pull request did not touch. The graph is built locally for Rust, TypeScript, JavaScript and Python (the index stops after 10 seconds and says *Partial*). A click selects and expands a node, Enter or a double-click re-centres the graph, **+N more** expands a level, and each node offers **Full view**, **Comment** and **Open in editor**; other languages show the card *Call graph not available for … yet*. Both views build offline, and nothing is kept after publish or discard.
- **Revalidation of saved reviews.** When the pull request of a review you saved gets new commits, Clúsia first moves your comments to where their code went, as before. Then, once nobody has pushed for 5 minutes (Config › Harness › *Wait for pushes to settle*, 1 to 60 minutes), your Claude Code reads every comment of the draft against the new commits and proposes one of four things: **kept**, **moved** (to a new line), **obsolete** (the code is gone) or **new wording**. It is one more Claude Code turn on your account per round of pushes, run in a session forked from the review's, and it shares the two places of the checks. Opening the review before the wait ends runs it at once. Nothing the agent proposes changes the draft until you click: the revalidation screen shows a row per comment with **Put it back** or **Keep the move**, **Keep and re-anchor** or **Remove comment** (the comment is marked obsolete, never deleted, and **Restore** brings it back), and **Keep mine** or **Use new wording**; **Accept all** applies the proposals that still match the comment. A suggestion for a comment you edited since is refused: *This comment changed since the suggestion*. A comment the agent did not answer for reads *Not checked*, never *kept*. One notification arrives per round (*Review #77 revalidated: 1 moved, 1 obsolete, 1 new wording*), or the usual *new commits* one if the run failed. Finalize warns when suggestions are still waiting and publishes the draft as it is. The text of a proposal comes from an agent that has read the pull request's own content, so treat it as a suggestion to verify. Turn it off with **Revalidate my draft** in Config › Harness: then only the deterministic move applies.
- **Settings.** Config › Harness: the program (found on your `PATH` for Claude Code and Codex; an absolute path for a custom command), extra arguments (for example `--model claude-opus-5-5`), whether to summarize, check security, audit and draw diagrams when a review opens (four boxes, each check or diagram is one Claude Code turn on your account), whether a draw includes the 3D keyword view (its own box), whether the Story is written when the Story view opens (its own box), the audit areas, whether to revalidate a saved review's draft when new commits arrive and how long to wait for pushes to settle, the time a check may take, the time a turn may take, how long an unanswered request waits before it is denied, the sandbox switch, and **Test**.
- **Codex.** Pick **Codex** in Config › Harness (or `clusia config set harness.kind codex`, or on the first-run screen when it is installed) and everything above runs on your own Codex login: the chat, permissions, Security, Audits and revalidation, each page naming the agent in use. It needs Codex **0.162.0 or newer**; Test runs `codex --version` and `codex login status` (no model turn) and reports an older version or a missing login. Clúsia starts one `codex app-server` per open review, in the review's worktree, and ends it when you publish, discard or quit, and after 30 minutes without a turn. Codex always runs in its **read-only sandbox**, so anything that writes or reaches the network becomes a request you decide in the same modal as before (Deny, Allow once, or Always for this review, which is Clúsia's rule, not Codex's). The sandbox switch and the "Claude Code settings" switch do not apply to it, and Clúsia never uses Codex's own session approvals or its bypass flags. Your Codex login is used as it is (`CODEX_HOME` is untouched); the GitHub token and your OpenAI keys never reach the process. Your own Codex execution rules (the `.rules` files in your Codex home) **still apply**, because the app-server has no way to turn them off for one thread: a command that one of your rules allows runs without Clúsia's modal, and that is your own rule on your own account. Clúsia asks Codex to use no hooks and no MCP servers for these threads, and the owner check `scripts/sp2-m5-check.sh` verifies both on your machine. A switch of agent applies to reviews you open afterwards; an open review keeps the agent it started with, and a saved review whose session belongs to the other agent starts a fresh one.
- **Custom command.** Pick **Custom command** in Config › Harness (or `clusia config set harness.kind custom`, or on the first-run screen), set **Program** to any program that speaks Clúsia's JSON-lines protocol, and everything above runs on it: the chat, permissions, Security, Audits and revalidation, each page naming the program (Test fills **Name** from the program's own answer, else the file name is used). The protocol, with every line and the caps, is in [`docs/harness-protocol.md`](docs/harness-protocol.md), and [`examples/harness/echo.py`](examples/harness/echo.py) is a complete example that calls no model. Clúsia starts the program once per turn in the review's worktree and talks to it over stdin and stdout; every permission it asks for goes through the same modal as before (an `other` request has only Deny and Allow once), and an edit outside the worktree is refused without asking. **Clúsia cannot sandbox a custom command:** it runs with your permissions, like any program you start. Like any program you run, it can also talk to the Clúsia daemon on this Mac. Clúsia removes your GitHub token (`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`) and every `CLUSIA_*` variable from its environment, and a stop or a deadline ends the program and its children. Security, Audits and revalidation always start a fresh session, so the chat's session is never touched. Run `clusia harness test [PROGRAM] [--permission]` to check a program against the protocol: it runs one turn of the program's model ("Reply with the word ok"), reads every line, and exits 0 when every check passes. A switch of agent applies to reviews you open afterwards; an open review keeps its program.

<p align="center"><img src="docs/assets/sp2-m1-agent-chat-light.png" alt="The Clúsia review with the agent chat: a question, file reads, an answer and a suggested comment with Accept into draft, Edit and Dismiss" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m2-permission-light.png" alt="The Clúsia review with a permission modal: Claude Code wants to run a command, the quoted reason, the exact command, the sandbox line, a countdown, and Deny, Allow for this review and Allow once" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m2-config-harness-light.png" alt="Config › Harness: Claude Code selected, the program, extra arguments, when to summarize, the turn timeout, how long an unanswered request waits, a good test result, the sandbox switch and what the agent may do without asking" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m3-security-light.png" alt="The Clúsia review's Security tab: three findings with a high, a medium and a low badge, the high one with a code suggestion, Add to draft, Edit first and Dismiss, and the medium one already in the draft" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m3-audits-light.png" alt="The Audits tab: six areas with a count, ok or Not checked, the Concurrency area selected with a finding that needs your OK, its proposed comment, and two passes" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m3-config-harness-light.png" alt="Config › Harness: the three When I open a review boxes, the check timeout and the audit areas with a custom area that has Edit and Delete" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m4-revalidated-light.png" alt="The revalidation screen of a saved review: a banner saying Claude Code checked your comments against two new commits, and a row each for a kept, a moved, an obsolete and a new-wording comment and one that was not checked, with Put it back, Keep the move, Keep and re-anchor, Remove comment, Keep mine and Use new wording" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m4-banner-light.png" alt="The Diff of a review with a compact banner above it: 3 suggestions from the revalidation, Review them" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m4-config-harness-light.png" alt="Config › Harness with the group When new commits arrive on a saved review: Revalidate my draft and Wait for pushes to settle" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m5-config-harness-codex-light.png" alt="Config › Harness with Codex selected: the Codex card reading codex app-server with your login, a good test result with the Codex version and login, and the sandbox row locked as Codex always runs in its read-only sandbox" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m5-permission-codex-light.png" alt="The Clúsia review with a permission modal that reads Codex wants to run a command, with Deny, Allow for this review and Allow once" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m6-config-harness-custom-light.png" alt="Config › Harness with Custom command selected: the amber notice that Clúsia cannot sandbox a custom command with a How to write one link, the Program, Extra arguments and Name rows, and a good test result reading Echo 1.0 answered in 0.2 s with protocol 1" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m6-permission-other-light.png" alt="The Clúsia review with a permission modal that reads Echo asks to do something, with its reason and Deny and Allow once" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m6-first-run-custom-light.png" alt="First run with the Custom command card selected and its Program field" width="720"></p>

## Tests

- **What it does.** It runs the pull request's own tests on your Mac, isolated: all of them, the ones near the change (in a file the PR touches, in the module of a changed function, or named by the agent), or one. Nothing runs when a review opens. `clusia tests owner/repo#123 --generate` probes the machine (no agent) and asks your agent, in one forked read-only turn, for a recipe; Clúsia writes it from the agent's answer to `.clusia/recipe.toml` in the worktree. The file is never committed.
- **The Tests tab.** A review's **Tests** tab starts empty with **Generate tests** and runs nothing on its own: the click is the one agent turn on your account that writes the recipe (a read-only fork of the review's session). The tab then shows the setup plan to approve (see below) and, once the setup is done, **Auto Tests**: the **Environment** (where tests run, the image or toolchain, what is reused, the services, who wrote the recipe and whether you approved it), the **Last run** (passed, failed and skipped, how long, where it ran, how many tests the repository has and how many are near the change), and the **Run the tests** card (**Run tests near this change**, **Run all tests**, **Stop**). Click ▶ on a row to run only that test. The list shows failed tests first, then passed, then skipped, with the filters **All**, **Failed** and **Near this change**; a failure's detail shows the command and the test's own output, with **Run again**, **Open in editor**, **Full log** and **Comment on this line** (a comment on a line the pull request changed goes to the draft on that line; any other goes to the draft as a general note). **Checks on GitHub** lists GitHub's checks by name with a mark for each. The tab's badge is `●` while something runs and the number of failed tests of the latest run otherwise. A run of an older commit shows **Stale**, never as the latest, and the tab asks again when the pull request gets a new commit. **Run Function tests** is the second sub-tab (see below). Everything the pull request, its agent or its tooling wrote (test names, output, step titles and commands, check names) is drawn as plain text: it is never a link and never acts when clicked.
- **The setup plan.** When the recipe is written, a modal opens once with every step: its title, its exact command, where it runs (`container`, `sandbox` or an amber `host` row for what runs on your Mac) and a `network` tag when it uses the network, then the test commands (`All`, `One test`, `List`) and the variables, which are fake values you can edit in the recipe. Each step has a checkbox, checked by default. **Approve selected** approves exactly the steps you checked and the test commands; **Approve all and set up** approves every step the modal shows, never a step you have not seen; **Edit recipe** opens the file in your editor. If the recipe changes while the modal is open, the modal shows the new plan and approves nothing until you look at it again. A recipe you edited shows as "Recipe edited by you", and a new proposal from the agent waits behind a banner until you click **Accept**.
- **Config › Tests.** **Where tests run** is `auto`, `container` or `local`; the engine Clúsia found (name, socket, running or stopped) with **Check again**; the limits per run (CPUs, memory, how long before a run is stopped, how many runs at once); and the **disk used by test environments** (images, caches, worktree outputs) with **Clean up…**, which asks first and removes only what Clúsia made.
- **Two runners.**
  - **Container**, when a Docker-compatible engine is installed: Colima, OrbStack, Docker Desktop or Podman, found even with launchd's thin `PATH`. Each run is a new `docker run --rm` with `--network none` (or the stack's internal network when the recipe has services), the worktree at `/work`, the clone's git folder read-only, cache volumes per repository and ecosystem, the CPU and memory limits of Config › Tests, and no variable from your environment.
  - **Local sandbox**, when there is no engine: Clúsia's own `sandbox-exec` profile. It has no network, and it writes only to the worktree, a temp folder per review and a cache folder per repository. It cannot read `~/.ssh`, `~/.aws`, `~/.config/gh`, `~/.netrc`, `~/.docker/config.json`, `~/.kube`, `~/.gnupg`, `~/Library/Keychains`, `~/.git-credentials`, `~/.config/git/credentials`, `~/.cargo/credentials` and `credentials.toml`, `~/.pypirc`, `~/.config/gcloud`, `~/.azure`, `~/.claude`, `~/.claude.json`, `~/.codex`, `~/.npmrc`, `~/.yarnrc.yml`, `~/.gem/credentials`, `~/.m2/settings.xml`, `~/.gradle/gradle.properties`, `~/.terraform.d/credentials.tfrc.json`, `~/.vault-token`, Clúsia's data folder or the clone's `.env*` files. A run starts from an empty environment, so no token reaches it. It can signal only its own processes.
  - `tests.runner` picks one (`auto`, `container`, `local`).
- **You approve first.** Anything that needs the network or changes state is a step in the setup plan: starting a stopped engine, pulling or building the image, `npm ci` and the like, the compose services the tests need. Each step shows its exact command, where it runs (amber, "on your Mac", for host steps) and whether it uses the network. The recipe's test commands are shown and approved too. Nothing from the recipe runs before that, not even the command that lists the tests. An approval belongs to the review and the recipe's exact contents: a recipe changed by you, the agent or the pull request asks again. A pull request that ships its own `.clusia/` folder is refused.
- **Your recipe stays yours.** Edit `.clusia/recipe.toml` as you like. Clúsia overwrites only what it wrote itself, and a new proposal from the agent waits until you accept it.
- **Services.** When the recipe names compose services, Clúsia starts its own copy under its own project, with no host folders, no published ports and an internal network. It never uses the stack you have running, and takes its copy down when you close, publish or discard the review, and when the daemon stops.
- **Disk.** Images are tagged `clusia/<repo>:<hash>` and reused while the recipe's image inputs hold. Images and cache volumes go when the last worktree of the repository goes; containers are `--rm`, and the 6-hour sweep removes any orphan `clusia-*` container. Clúsia removes only what it labelled, never a base image you pulled. The last 5 runs per commit (20 in all) and their logs (10 MB each at most) are kept, and go when the review is published or discarded. Runs on an older commit show as *Stale*.
- **Never.** Clúsia never installs an engine or a toolchain, never copies an `.env` file (the recipe lists fake values you can edit), never connects the tests to your own running services, and never runs anything you did not approve. A setup step in the local sandbox does not see your `~/.npmrc`, so a private registry needs a container engine or a project-level `.npmrc` without the token.
- **GitHub's checks** appear by name next to the local runs.

<p align="center"><img src="docs/assets/sp4-m1c-tests-empty-light.png" alt="The Tests tab before anything is generated, with the Generate tests button" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1b-tests-auto-light.png" alt="Auto Tests: the environment, the last run, the test list, a failure's detail and GitHub's checks" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1b-tests-setup-light.png" alt="The setup plan: each step with its command and where it runs, the test commands and the fake variables" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1b-config-tests-light.png" alt="Config › Tests: where tests run, the limits and the disk used" width="720"></p>

- **The limits.** A test run executes the pull request's own code. The container and the sandbox are what keep it in. The local sandbox relies on `sandbox-exec`, which Apple deprecated but which still works; if it stops working, the local runner refuses and asks for an engine. What else to know:
  - the dependency caches of a repository (its cache folder and volumes) are shared by every pull request of that repository, so one pull request can leave something in them that a later run uses;
  - a recipe's `runner = "local"` picks the sandbox even when an engine is installed; the setup plan shows the runner, and the approval covers it;
  - in the local sandbox, a process that calls `setsid` leaves the run's process group, so Stop, the timeout and closing the review do not end it; it keeps the sandbox's limits;
  - a setup step that has the network uses Docker's bridge network, which can reach your local network, as Docker's networking allows;
  - Go test names carry no package, so two packages with a test of the same name are listed once.

### Run Function tests

- **What it is.** The same **Generate tests** click also has the agent write, for each changed function, cases with typed parameters and fake values, and one small driver that calls the function. Nothing runs on open, and the cases never run until you click. The **Run Function tests** sub-tab lists the changed functions on the left (a file in a language Clúsia does not read, such as Swift, shows as the file and *not supported yet*), the cases of the selected one in the middle and the result of the open case on the right.
- **What you can do.** Edit any value (it saves on Enter, and **Reset** puts the agent's value back), add a case with **+ Add a case** and remove your own, ask the agent for **New fake values** for a case or for more cases with **Ask … for more cases** (each is one more agent turn on your account), and run one case, every case of a function, or **Run all cases** of the pull request. **Stop** ends the run: the case that runs ends *Stopped* and the rest do not run. A function whose signature changed since its cases were written shows *The signature changed since these cases were written* and offers **Write new cases**, not a run.
- **How a case runs.** One process per case, with the Auto Tests' runner: the same container or sandbox, no network, the same limits and the same cleanup. It runs only after the function commands were approved in the setup plan (they are listed with the test commands). Values reach the driver only as environment variables (`CLUSIA_ARG_*`), never in a shell string, a source file or a path.
- **What a result shows.** What the call returned, the state after the call against what was expected, the output, the time and where it ran. **Show driver code** opens the driver as plain text, and **Comment on the function** opens the composer with the function and its failing case; both are also offered before a first run. A result of other values or of an older commit is marked and never counted.
- **The drivers.** Python and JavaScript/TypeScript drivers are scripts under `.clusia/functions/<function>/`. A Rust driver is a `#[test] fn clusia_case()`.
- **The Rust placed file.** For the run only, Clúsia copies the Rust driver to `<package>/tests/clusia_driver_<id>.rs`: no other place makes cargo build a test against the package. It is removed when the cases end, also after **Stop** or a timeout. While it is there `git status` shows it plainly, and nothing else of the working tree is written.
- **Never.** No case runs on open and nothing runs without a click. No value reaches a shell or a path, no symbolic link is followed, the pull request's own `.clusia/` is refused, and test code is not listed as a function.
- **From the command line.** `clusia tests owner/repo#123 --functions [--json]` lists the changed functions, their cases and the last result of each. `clusia tests owner/repo#123 --run-cases [--function SLUG_OR_NAME [--case ID]]` runs the cases and streams the results; the exit code is the run's: `0` every case passed, `1` any failed or erred, `124` timed out, `130` stopped.
- **Known gaps.** A driver that escapes with `setsid` is not caught (#325). Drivers build in the shared target folder, so a hostile build script shares it with the Auto Tests (#326).

<p align="center"><img src="docs/assets/sp4-m1c-tests-functions-light.png" alt="Run Function tests: the changed functions, the cases of TokenStore::refresh and the result of the failed case" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1c-tests-functions-running-light.png" alt="Run Function tests while every case runs, with Stop in place of Run all cases" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1c-tests-functions-stale-light.png" alt="A function whose signature changed since its cases were written, with Write new cases" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m1c-tests-functions-driver-light.png" alt="The driver of a function opened as plain text" width="720"></p>

### QA cockpit: scenarios, benchmarks and main

- **What it is.** The engine behind the QA cockpit, with everything you can do from the terminal; the window that draws it is described in [QA cockpit: the screen](#qa-cockpit-the-screen). Your agent writes end-to-end **scenarios** from the diff: a title, a purpose, steps, typed inputs with fake defaults, one run command and the script files. You edit the values, the script and the command. It also writes one **benchmark** per changed function, a loop that runs under the function command you already approved. Nothing runs until you ask, and nothing wakes on a timer while nothing runs.
- **What you approve.** A scenario's **command and script text** are approved by you before anything runs: `clusia tests owner/repo#123 --approve-scenario SLUG` prints the command and every script and asks. Change the command or a script, and the approval is gone until you approve again. A script's name is 1 to 31 letters, digits, `_` or `-` and one of `.sh .py .mjs .js .ts .rb .json .txt`; `edits.json` is Clúsia's own file and no script can take its name. Values never need approval, because they reach the script only as environment variables (`CLUSIA_ARG_<NAME>`), never in a shell string, a source file, a path or the command. The scenario runs from a read-only copy of the exact bytes you approved.
- **Run on main too.** `--on-main` prepares a second worktree at the commit your pull request's diff is against (the merge base, not whatever was merged since). Main has **its own setup plan and its own approval**, its own temp folder, its own caches and volumes, and the same image as the pull request, so neither side warms the other and its first run builds from scratch. Nothing runs in main's worktree before you approve that plan. If main's tree ships its own `.clusia/` folder, main's plan is blocked, as the pull request's would be. A recipe with services is not compared with main yet.
- **How a comparison runs.** The pull request and main run **alternated**, for several rounds each (3 per side for a scenario, 5 × 6 s for a benchmark; you can raise them to 10, never more), after one warm-up round per side that is never counted. Both sides use the review's one runner, and memory and CPU are sampled on both by the same sampler. The table gives each metric's median and Δ, and `Better` or `Worse` appears only when the gap is larger than the noise and at least 5%; anything else is `≈`. The noise is the **spread**: the range of a side's rounds, after dropping the one round farthest from the median when there are 5 or more, so one hiccup does not widen it. With fewer than 3 finished rounds on a side, or a side from an older commit, base, values or runner, there is no verdict. One line sums it up ("Worse than main: p95, memory"). A scenario that gives the same result and outputs on both sides is flagged "Doesn't exercise the change". A comparison has a 30-minute budget and **Stop** ends it with the rounds so far and no verdict.
- **The QA copilot.** `--copilot "TEXT"` (or `--copilot explain --scenario SLUG`) has your agent explain a finished comparison or suggest what to try next, in plain text; one suggestion becomes a scenario or a benchmark only when you ask for it. `--as-comment SLUG` prints a scenario as a suggested comment you can post yourself. Ctrl-C during `--copilot` stops whatever the review is running, as the window's Stop does.
- **From the command line.**
  - `clusia tests owner/repo#123 --scenarios [--json]` lists scenarios and benchmarks with their status, comparison and verdict.
  - `--write-scenarios [--describe TEXT]`, `--approve-scenario SLUG [--yes]`, `--run-scenarios [--scenario SLUG] [--on-main [--yes]]`, `--bench SLUG_OR_NAME [--on-main [--yes]] [--write]`, `--copilot TEXT [--scenario SLUG | --bench SLUG_OR_NAME]`, `--as-comment SLUG`.
  - The exit code is the run's on the pull request: `0` every round passed (or every benchmark round finished), `1` any failed or erred, `124` timed out, `130` stopped, `2` an unknown or ambiguous name. A worse number never changes it.
- **What it samples, and its limits.** Memory and CPU are read four times a second: from the process group in the local sandbox, from the container's cgroup in a container. A process that calls `setsid` leaves the group and is neither sampled nor stopped, so the numbers cover the process group only (#325). In a container the sampler is a small shell loop inside the run's own container, so it adds the same small load to both sides. Main's caches follow the ecosystems of this pull request's recipe. Rounds on one Mac are noisy by nature: the spread is there to say so.
- **Disk.** Main's worktree, its build output and its volumes are per review and can take as much disk as the pull request's own. They go when you publish or discard the review, and when Prune removes its worktree.
- **Never.** Nothing runs without a request. No scenario runs that is not the approved one; nothing runs in main before main's own approval. Nothing is written but `.clusia/e2e/<scenario>/`, `.clusia/functions/<function>/bench.*` and, for a Rust benchmark, one file under the package's `tests/` for the length of a run (and the same two places in main's worktree). No symbolic link is followed. A pull request that ships its own `.clusia/` folder is refused. A benchmark whose loop file (not a Rust one) changed after the run was asked refuses its round with "The benchmark changed since this run started", so what ran is what was hashed.

### QA cockpit: the screen

The window draws the cockpit above on the Tests tab. It reads what `clusia tests … --scenarios` says and sends the same asks, so what you click here is what the terminal does.

- **Opening it.** On the Tests tab, click **Open the QA cockpit →** (it sits in the sub-tab bar, so it shows when the tab has its sub-tabs). The cockpit takes the tab's whole body; **‹ Tests** goes back.
- **Three columns.**
  - Left: the list of scenarios and benchmarks with their status, **+ Ask the copilot for a scenario**, **Run on main too** and **Run all**.
  - Center: the selected item's inputs (scenario) or values and loop (benchmark), its script, memory and CPU during the run with this pull request solid and main dashed, the errors and the run buttons.
  - Right: *This PR vs main* with the table and the verdict line, and the QA copilot.
- **Approvals.** **Approve and run…** shows the command and every script before anything runs. Change a script and it asks again. Values reach the script only as `CLUSIA_ARG_*` environment variables, never in a shell string.
- **Main.** **Run on main too** prepares main from its own plan, which you approve in **Prepare main**. Its caches are its own.
- **The noise rule.** A Better or Worse appears only when the gap is larger than the noise (the spread) and at least 5%. With fewer than 3 rounds, a stopped run, or a side from an older commit, base, values or runner there is no verdict, and a scenario that gives the same result on both sides is flagged.
- **Suggest as a test in a comment** puts the scenario's text in your general comment; you post it yourself.
- **Never.** Nothing runs without a click. No verdict comes from a stale or partial comparison. No text from the pull request or the agent is rendered as markup or a link. No timer wakes the window while nothing runs.
- **Not in this version.** Editing a script in the window (use `.clusia/e2e/` and the CLI) and the loop file's text. Load tests have their own group: see [Load: the cockpit's Load group](#load-the-cockpits-load-group).

<p align="center"><img src="docs/assets/sp4-m2b-cockpit-entry-light.png" alt="The Run Function tests sub-tab with the Open the QA cockpit button" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m2b-cockpit-empty-light.png" alt="The QA cockpit before anything is written" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m2b-cockpit-scenario-light.png" alt="The QA cockpit on a scenario: inputs, script, charts and the comparison with main" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m2b-cockpit-bench-light.png" alt="The QA cockpit while a benchmark runs live" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m2b-cockpit-approve-light.png" alt="The Run this scenario? approval modal" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m2b-cockpit-main-light.png" alt="The Prepare main modal" width="720"></p>

### Start the system

- **What it is.** The pull request's own code, running, so you can call it. When the recipe the agent wrote has a `[system]` section (a start command, named ports, an optional health check and fake variables), `clusia system start owner/repo#123` starts that command in a container of the engine you already have, with the review's services (if the recipe has any) beside it. Nothing starts on its own: not when a review opens, not on a new commit, not when an approval arrives. The window draws it on the Tests tab: see [Start the system: the System sub-tab](#start-the-system-the-system-sub-tab).
- **What runs where.** The start command and the health command run in the container, in `/work`, with the approved test image, as the recipe's `tests.all` does. The services are the review's own compose stack, started by the setup plan's host step. Your Mac runs only Docker's own commands and Clúsia's health check, which is one `GET` to a port of the system on `127.0.0.1`.
- **You approve first.** The setup plan has a **SYSTEM** section: the start command, the health check, the ports, the variables (test values), the network choice and the endpoints, and one more step, **Build Clúsia's port forwarder**. `clusia system start` prints that section and asks (`--yes` skips the question) before it sets up and starts anything. "Approve all" never approves the system: only a client that names it does, as `clusia system start` does after printing the section. An approval belongs to the recipe's exact contents, so any edit to `[system]`, by you, the agent or a refresh, changes the recipe hash and asks again; `clusia system restart` refuses until you have approved the new plan. A system still running the recipe from before says "Started from an older recipe; restart to use it", and `clusia system start` restarts it once you approve the new one. `clusia system fix owner/repo#123` asks the agent (one turn on your account) to fix a start that failed or an unhealthy system, and prints the new SYSTEM section to approve.
- **Ports.** Every port opens on `127.0.0.1` only, never on another address. The system sits on an internal network, which cannot publish a port, so Clúsia runs a **forwarder** of its own on a second network: an Alpine image with `socat` that Clúsia builds once from `alpine:3.20` (about 10 MB). `socat` is GPL-2.0 and runs as a separate program in its own container; Clúsia never links it. The engine picks the free host port, so the port you see (`api  :8080 → 127.0.0.1:49152`) changes on every start. A start fails, and is torn down, when the engine reports any other address.
- **Network.** The system has no outbound network, and no DNS outside its own networks. `clusia system network owner/repo#123 on` allows it for this review, `off` takes it away again; either restarts a running system, and refuses (changing nothing) when the recipe changed since you approved it.
- **Where to test.** The endpoints the pull request adds or changes, read from the diff by your agent when the recipe is generated (or again with `clusia system endpoints owner/repo#123 --write`, one turn on your account) and kept in `.clusia/system/endpoints.toml`. `clusia system status owner/repo#123` lists them as `1. POST /oauth/token · api`, and, while the system runs, the `curl` of each. Clúsia builds the `curl` and **Send** from the endpoint's checked parts and the mapped port, never from agent text in a shell: each value is quoted, a body goes through `--data-raw`, and a header cannot set `Host`. `clusia system send owner/repo#123 1` (the number `status` prints, or the exact id `"POST /oauth/token"`) sends that request and prints the status, the time, the headers and the first 64 KB of the body. Send and the health check reach only this system's mapped ports, use no proxy and follow no redirect.
- **Logs.** `clusia system logs owner/repo#123 [--process start|service:NAME] [--lines N] [--follow]` prints the last lines of the start command and of each service. The daemon keeps 2000 lines per process in memory and 10 MiB per process on disk, and sends new lines in batches four times a second at most; a flood shows as `… 12 lines skipped …`. `--follow` keeps printing until the system stops or fails; Ctrl-C ends it and leaves the system running.
- **When it stops.** When the review closes, is published or is discarded; when the last Clúsia window closes and does not come back within 10 s (a system you started from the terminal is kept, since `clusia system start` asks for that); when the daemon stops; and with `clusia system stop owner/repo#123`. Ctrl-C during `start`, `restart` or `network` stops the system it started (a second Ctrl-C leaves at once). Ctrl-C during `stop` ends the command only: the stop already asked for goes on in the daemon, and `clusia system status` says when it is down. A restart of the daemon leaves no system behind, and the 6-hour sweep and the one at start remove any `clusia-system-*` container or network.
- **The limit.** `tests.systems_max` (2 by default, 1 to 4) is how many systems run at once, across reviews; a start over the limit says which review's system to stop first. Raise it with `clusia config set tests.systems_max 3`.
- **Container only.** A system needs Docker or Colima (or another Docker-compatible engine). A review whose tests run in the local sandbox says so and starts nothing; the recipe stays valid.
- **The commands.** `clusia system start|stop|restart|status|logs|send|network|endpoints|fix owner/repo#123`; `--json` is the global flag. Exit codes: `start` and `restart` 0 Running, 1 Failed, 124 Unhealthy (the system keeps running and the output says so), 130 stopped; `status` 0 only when Running, 1 Unhealthy or Failed, 4 Starting, Not started, Stopped or Stopping, so a script can wait for it; `send` 0 for a 2xx or 3xx, 1 for any other status or a connection error, 124 when nothing answered in 30 s; `logs --follow` 0 stopped, 1 failed, 130 Ctrl-C; usage errors 2.
- **Never.** Nothing starts without a request, or on an edited `[system]`. No port opens off `127.0.0.1`. The system gets no outbound network unless you allow it. Send and the health check reach only this system's mapped ports and follow no redirect. Agent text never reaches a shell. Nothing is written but `.clusia/recipe.toml` and `.clusia/system/endpoints.toml`, through no symbolic link. No `clusia-system-*` container or network is left after the review, the app or the daemon ends.
- **Main's system.** Add `--main` to `start`, `stop`, `restart`, `status`, `logs` or `send` for main's system: see [Load: this PR vs main](#load-this-pr-vs-main). `network`, `endpoints` and `fix` stay per review.
- **Known gaps.** The dependency caches of a repository are shared by every pull request of it, and by the system (#326).

### Start the system: the System sub-tab

The window draws the system above on the Tests tab. It reads what `clusia system status` says and sends the same asks, so what you click here is what the terminal does.

- **Where it is.** Tests tab → **System**, the third segment of the sub-tab bar next to **Auto Tests** and **Run Function tests**; it shows whenever the tab has its sub-tabs. The left column holds the system's state; the right column holds **Where to test** and the logs.
- **What each state shows.** The head has a dot and the state: **Not started** (grey), **Starting** with its stage and a spinner, **Running** (green) with the commit, the health check and its last result, **Unhealthy** (amber), **Stopping…**, **Stopped** with why, and **Failed** (orange). Under it: the start command card from the recipe (**FROM THE RECIPE** before the first start, **START COMMAND · APPROVED** or **NOT APPROVED** once it ran), the ports, the services, the **Outbound network** toggle, and **▶ Start the system**, or **■ Stop** and **Restart** while it runs. On a failure, the **WHAT RAN** block shows the command, where it ran, its exit code and its last lines, with **Ask <agent> to fix the start** (Failed) or **Ask <agent> why** (Unhealthy), one turn on your account, and **Edit recipe**.
- **The approval, and when it asks again.** When the recipe's system is not approved or its setup is missing, **▶ Start the system** opens **Start the system for #N** with SETUP and SYSTEM: the steps to set up, then the start command, the health check, the ports, the variables (test values), the network and the endpoints. **Approve** approves it; **Approve and start** approves it, sets it up and starts it once the setup is done, never on a plan that changed meanwhile. **Approve all and set up** in the Tests tab's own plan also approves the SYSTEM section it shows, never one it did not draw. Any edit of `[system]`, a new commit that changes the recipe or a finished setup step makes the window ask the daemon again; an edit shows **NOT APPROVED** and the next Start asks again.
- **Ports on 127.0.0.1, and the links.** Each port reads `http://127.0.0.1:<port>/…` with the container's port under it. A click opens it in your browser, and only for a mapped port of the system you are looking at; a port with no mapped host port reads "not published yet".
- **The network toggle.** Off by default. Turning it on asks first (the system's code can reach the internet, and a running system restarts); turning it off is immediate.
- **Where to test.** The endpoints the pull request changes, each with why it changed. The selected one shows Clúsia's `curl` with **Copy curl**, and **Send** with its result: the status, the time, the size, the headers (**headers · n**) and a body cut at 40 lines. **Ask again** has your agent read the endpoints from the diff again (one turn on your account); when they were read at an older commit the card says so and offers **Refresh**. Send is available only while the system is Running, or with **Send anyway** while it is Unhealthy.
- **Logs and their caps.** One tab per process (the start command and each service), with **Follow** and **Copy**. The daemon keeps 2000 lines per process; the pane draws the last 400 lines, each cut at 500 characters, and says how many earlier lines it does not show. A flood shows as `… 12 lines skipped …`, and a restart starts the numbering over.
- **When it stops.** When you close, publish or discard the review, click **■ Stop**, or quit Clúsia (after 10 s). A connection to the daemon lost for longer than 10 s stops the window's systems too, and on reconnect the card says "Stopped when Clúsia quit". A system you started from the terminal with `clusia system start` is kept.
- **Never.** Nothing starts, stops or sends without a click. No text from the pull request or the agent is rendered as markup or a link; only the port URLs Clúsia builds are links. No URL but a mapped `127.0.0.1` port opens. No timer wakes the window while nothing changes.
- **Not in this version.** Main's system, load tests, and editing the recipe in the window (use **Edit recipe** and the CLI).

<p align="center"><img src="docs/assets/sp4-m3b-system-idle-light.png" alt="The System sub-tab before the system started: the recipe's start command, ports, health and services, the network toggle, Start the system and the changed endpoints" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m3b-system-running-light.png" alt="The System sub-tab with the system running: the ports as 127.0.0.1 links, Stop and Restart, the curl of POST /oauth/token with its result, and the logs" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m3b-system-unhealthy-light.png" alt="The System sub-tab with the system unhealthy: postgres exited, the WHAT RAN block, Ask Claude Code why and the postgres log" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m3b-system-setup-light.png" alt="The Start the system for #123 plan with its SETUP and SYSTEM sections and Approve and start" width="720"></p>

### Load: this PR vs main

- **What it is.** The same HTTP load sent to the pull request's running system and to main's, so you can see whether the change made an endpoint slower, heavier or more error-prone. Clúsia sends it with its own small load generator (no k6, no wrk), only ever to this review's systems on `127.0.0.1`. Nothing starts, loads or sends without a request.
- **Main's system.** `clusia system start owner/repo#123 --main` runs the pull request's `[system]` from main's worktree (the commit your diff is against), after main is prepared with **its own approval**, which includes its SYSTEM section. It has its own names (`…-main`), its own compose project for `[services]`, its own logs and its own ports on `127.0.0.1`, and counts as one more system under `tests.systems_max`. `stop`, `restart`, `status`, `logs` and `send` take `--main` too. It stops with the review, the app or the daemon, as the pull request's does.
- **Load tests.** `clusia tests owner/repo#123 --write-loads [--endpoint "POST /oauth/token"]` has your agent write one load test for each changed endpoint that has none, or the one of that endpoint (one turn on your account). Each is kept in `.clusia/load/<slug>/load.toml`: the endpoint's method, path and port (from the endpoints file, never the agent's), headers, body, params and typed inputs with fake defaults, the connections (or a rate of requests a second), the seconds a round, the warm-up and the rounds. Load tests need no approval of their own: they are values sent over HTTP to systems you already approved and started. `--loads` lists them as `  mint-tokens  POST /oauth/token · 10 connections · as fast as it goes · not run`, with the last comparison.
- **A run.** `clusia tests owner/repo#123 --run-load SLUG` sends the load to the pull request's system for one round. `--on-main` compares: with `[services]`, each side's compose project restarts first (the pull request's, then main's) and each system is waited for until it answers its health check again; each side gets a warm-up that is never counted; then the rounds **alternate** (this PR, main, this PR, …), so the idle side gets no traffic. Each round is guarded again right before it starts: a system that stopped is never loaded, and the comparison ends with "The system of main stopped" (or "of this pull request"). Each round prints as `round 2/3 · main · p95 41.2 ms · 812.4 req/s · 0 errors`; at the end come the rows (p50, p95, p99, requests a second, error rate, memory, CPU) and the verdict, under the same noise rule as scenarios. Errors on this pull request over a clean main are called out.
- **Exit codes.** `0` done, `1` failed or worse than main, `2` usage, `3` the daemon is not running, `124` timed out, `130` stopped. `--json` prints the final load test with its comparison.
- **Never.** Load goes only to this review's mapped `127.0.0.1` ports, never to another host, and never to a side whose system is not running. Nothing in a load test reaches a shell: method, path and port come from the endpoint, and every header, body and value is sent as data. No text from the pull request or the agent is printed as anything but text.
- **In the window.** See [Load: the cockpit's Load group](#load-the-cockpits-load-group).

### Load: the cockpit's Load group

The window draws the load tests above in the QA cockpit, under scenarios and benchmarks. It reads what `clusia tests … --loads` says and sends the same asks, so what you click here is what the terminal does.

- **The group.** **LOAD · ON DEMAND · n** lists each load test as `POST /oauth/token` with its status (`not run`, `p95 +62% · worse than main`, …). Under them, each changed endpoint without a load test has a **Write** link, and **+ Write load tests with <agent>** writes one for every endpoint that has none (one turn on your account). With no endpoints read yet, the group says to start the system and read its changed endpoints.
- **The editor.** The center shows the request (the typed inputs, the headers and the body, which can use the inputs as `{{name}}`) and the load (connections, a rate or *as fast as it goes*, seconds a round, rounds a side), with the warm-up and the limits under them: at most 256 connections, 5 000 requests a second, 10 rounds of 60 s a side. A change is checked and saved when you leave the field; a bad value stays under it and nothing is saved. A body with line breaks, or longer than 200 characters, is edited in `.clusia/load/<slug>/load.toml`. The method, path and port are the endpoint's and are not edited. **Reset** brings back what the agent wrote; **Remove** deletes the test; **Ask <agent> to write it again** rewrites it.
- **A run.** **▶ Run on this PR** sends the load to the pull request's system; with **Run on main too** it reads **▶ Run on this PR and main** and alternates the rounds as `--run-load --on-main` does. Beside the button: which systems must be up and about how long the run takes. A run is off until the pull request's system is running (**Open System** takes you to it) and, on main, until main's system is running: **Main's system · Not started** with **▶ Start main's system**, or **Prepare main** when main's plan with its SYSTEM section is not approved yet, and **■ Stop** while it runs. With `[services]` in the recipe, scenarios and benchmarks run on this pull request only; load tests still compare with main, as each system has its own services.
- **The result.** *This PR vs main* shows p50, p95, p99, requests a second, the error rate, peak memory and CPU, each with its spread, and the verdict under the noise rule. Memory and CPU during the median round are drawn as for a scenario. Errors list each status or failure with how many times it happened.
- **Never.** Nothing writes, starts, stops or runs without a click; the window only reads the cockpit and both systems. Load goes only to this review's systems on `127.0.0.1`. No text from the pull request or the agent is rendered as markup or a link.
- **Not in this version.** A live p95 chart while the run goes, **Suggest as a test** for a load test, and marking an endpoint "new on this PR".

<p align="center"><img src="docs/assets/sp4-m3d-cockpit-load-light.png" alt="The QA cockpit on the load test POST /oauth/token: its request and load, memory and CPU during the run, and This PR vs main with p95, errors and memory worse than main" width="720"></p>
<p align="center"><img src="docs/assets/sp4-m3d-cockpit-load-main-light.png" alt="The QA cockpit on a load test with Run on main too while main's system is not started: Start main's system" width="720"></p>

## Notifications and login

Clúsia notifies you when:

- you are asked to review a pull request;
- new commits arrive on a pull request you reviewed;
- someone replies in a thread you started or joined;
- someone mentions you;
- CI fails on a pull request you opened;
- syncing with GitHub has a problem (an expired token, no connection for more than 10 minutes, a rate limit);
- a damaged settings or state file was set aside.

In Config › Notifications each event has its own switches for the tray list, macOS banners and sound. There are four soft bundled sounds (with a preview), **Do not disturb** hours and weekdays, *Follow macOS Focus*, *Group bursts* (updates to one pull request within 2 minutes become one banner), and a button that sends a test notification. Do not disturb silences banners and sound, never the tray list.

Config › General has **Start at login**. **Quit** in the tray stops everything (tray, window and daemon) until you open Clusia.app again.

<p align="center"><img src="docs/assets/sp1-m6-config-notifications-light.png" alt="Config › Notifications: for each event, whether it reaches the tray, macOS and plays a sound, the sound, Do not disturb hours and weekdays, Follow macOS Focus, Group bursts and the macOS permission" width="720"></p>

## Where things live

| What | Where |
|---|---|
| The app | `/Applications/Clusia.app` (or `~/Applications`) |
| The `clusia` command | a link in `/usr/local/bin` (or `~/.local/bin`) |
| Reviews and settings | `~/Library/Application Support/Clusia` |
| Logs | `~/Library/Logs/Clusia/daemon.log`, `app.log`, `tray.log`, and `daemon.launchd.log` for what the login agent printed |
| The agent's chat logs | `~/Library/Application Support/Clusia/agent/` (one `.jsonl` log and one `.state.json` per review); the agent reads `.clusia/review.md` in each worktree |
| Test records and logs | `~/Library/Application Support/Clusia/tests/` (one `.json` per review, `logs/`, `tmp/`, `cache/`); the recipe is `.clusia/recipe.toml` in each worktree |
| The login agent | `~/Library/LaunchAgents/io.github.rzorzal.clusia.daemon.plist` |

[`docs/daemon.md`](docs/daemon.md) has the environment variables, files and log rotation.

**Privacy:** your GitHub token comes from `gh` or the macOS Keychain and never appears in logs or output. Clúsia talks to GitHub and, if you add a key, to Giphy, and to nothing else (the agent is your own Claude Code, which talks to Anthropic under your account). Your own clone is never checked out or branched: Clúsia only adds refs under `refs/clusia/` and works in separate worktrees.

## Troubleshooting

**No notifications.** Run `clusia notifications status`: it shows the macOS permission the tray sees, whether the tray is running, whether Clúsia follows macOS Focus (then banners stay silent while a Focus is on), the quiet hours, and what became of the last notification posted and the last one that was not, with why. `clusia notifications test` posts one through the tray and says whether macOS took it; when macOS was never asked, it asks. Then check System Settings › Notifications › Clúsia (allowed, with Banners or Alerts) and any Focus that is on. If you reinstalled a build that is not signed with a Developer ID, check that System Settings still lists Clúsia as allowed: macOS may treat the new copy as a new app. `tray.log` has one line per notification posted or not posted, and the permission at start and whenever it changes. Config › Notifications shows the permission too, with **Open System Settings**.

**`clusia: command not found`.** The link went to `~/.local/bin` and that folder is not on your `PATH`. Add `export PATH="$HOME/.local/bin:$PATH"` to your shell profile.

**The tray is gone after a crash.** Open Clusia.app again. launchd restarts the daemon by itself after a crash.

**The agent says "Install Claude Code or set its path".** Config › Harness › Program: leave it empty to look on your `PATH`, or give the full path of `claude`, then press **Test**.

**The agent says "Run `claude` once in a terminal".** Claude Code is not signed in. Run `claude` in a terminal and sign in, then ask again.

**The agent says a command was denied: "no answer in time".** Nobody answered the permission request within the time in Config › Harness › *Deny unanswered requests after* (2 minutes by default). Ask again, and answer in the window, from the notification or at the terminal. Check System Settings › Notifications › Clúsia if no notification came.

**A command fails with no network.** The sandbox is on: commands run with no network and can only write in the review's worktree. Turn it off in Config › Harness (*Run commands in a sandbox*) if you really need it, and read the modal's last line before you allow anything.

**A check says "Waiting for another check".** Two checks run at once across all your reviews; this one starts when a place is free. **Stop** on a running check frees it.

**A check failed or ran out of time.** The tab shows why and **Try again**. A check stops after the time in Config › Harness › *Check timeout* (10 minutes by default). It never changes your draft by itself.

**The Security tab says "Checked an older commit".** The pull request got a new commit after the check. Press **Check again**; with *Check security* on in Config › Harness it also runs again when you reopen the review.

**A saved review was not revalidated.** It needs *Revalidate my draft* on in Config › Harness, a program Clúsia can find, and a pull request that is still open. The run starts after the wait for pushes to settle (5 minutes by default; every new push restarts it) or when you open the review. The review's screen says *Waiting for pushes to settle* with **Revalidate now**, or why it failed with **Try again**.

**The revalidation says "This comment changed since the suggestion".** You edited, moved or removed that comment after the agent made its proposal, so the proposal no longer fits it. Run **Revalidate now** to get a new one; nothing was applied.

**Put it back is disabled.** The line the comment was on before this round is not in the pull request's diff any more, and GitHub would refuse a comment there. Keep the move, or **Keep and re-anchor** on a line of the diff.

**Hooks do not run in the agent's chat.** On purpose: your Claude Code hooks (notifiers, sounds) are off for turns Clúsia starts in the background.

**Something looks wrong.** Read the logs in `~/Library/Logs/Clusia`, starting with `daemon.log`.

**Stop everything.** Choose Quit in the tray, or run `clusia daemon stop`.

**Start fresh.** Run `clusia uninstall`, move `~/Library/Application Support/Clusia` to the Trash, and install again. This deletes your saved drafts and settings.

**`clusia tests` says the engine is stopped.** The environment line names the start command (`colima start`, open OrbStack or Docker Desktop, `podman machine start`). Run it yourself, or approve the **engine** step in `--setup`.

**The setup says "<Engine> can't see <path>".** Your engine's VM does not share that folder. Share it (Colima: `mounts` in `colima.yaml`) and run `--setup` again.

## Uninstall

```sh
clusia uninstall
brew uninstall clusia    # only if you installed through Homebrew
```

`clusia uninstall` removes the app, the login agent and the `clusia` link. Your reviews and settings stay in `~/Library/Application Support/Clusia` until you delete that folder.

Builds from before the ad hoc signing may have left a signing identity in your login keychain. Remove it with:

```sh
security delete-identity -c "Clúsia Local"
```

## The name and the mark

*Clusia* is a genus of tropical American plants, named after the 16th-century botanist Carolus Clusius, who was known for describing plants with great care. In Brazil, *Clusia fluminensis* grows on the restinga, the sandy coast where salt, wind and strong sun leave little else standing. It manages with thick, waxy leaves and with a kind of photosynthesis that takes in air at night to save water.

One of its relatives, *Clusia rosea*, is known as the **autograph tree**: whatever you write on its leaves stays there, without harming the plant. That is what a good review does. It leaves a clear, lasting note on someone else's work and makes it stronger.

The mark is that leaf. The two written lines are review comments, and the orange point is the one thing that still needs attention. The colors carry the same meaning in the app: green for additions and approval, orange for removals and risk.

<p align="center"><img src="docs/assets/brand/overview.png" alt="The Clúsia mark on light and dark backgrounds, the app icon, and the menu bar icon with and without the new-activity dot" width="720"></p>

Brand files (SVG, menu bar templates at 1× and 2×, app icon `.icns`) live in [`docs/assets/brand`](docs/assets/brand). The accent colors are green `#2F9E44` / `#4CC35F` and orange `#D9572B` / `#F07A4A` (light / dark surfaces).

## How it is built

Clúsia is a Rust workspace with four programs that talk over a local Unix socket:

| Program | What it does |
|---|---|
| `clusiad` | The background service. It syncs with GitHub, manages worktrees, keeps review drafts and publishes reviews. It is the only part that holds state or secrets. |
| `clusia-tray` | The menu bar icon and popover (native AppKit). It is the app you open (Clusia.app), the only part that posts notifications, and it keeps the daemon running. |
| `clusia-app` | The main window (Bevy): Home, Config and the review screen (diff in Unified or Split with syntax colors, rich-text comments with one composer: formatting, emoji, Giphy GIFs, image links and a preview; finalize), plus a first run for a new machine. Opening it starts the daemon if needed, and a second launch brings the open window forward. |
| `clusia` | The command-line interface. |

## Development

Every change passes the same gate:

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Tests never call the real GitHub, the real `gh` or the real Keychain. Other scripts in `scripts/`:

- `m6-check.sh`: the owner check for install, launch and notifications, run on a real Mac with someone at the keyboard (it stops the daemon and the tray);
- `sp2-m1-check.sh --pr owner/repo#N`: the owner check for the agent chat, run on a real pull request with your own Claude Code (it asks first, spends a little of your usage and publishes nothing);
- `sp2-m2-check.sh --pr owner/repo#N`: the owner check for agent permissions, run on a real pull request with your own Claude Code (it asks first, changes three settings and puts them back, makes you answer every request yourself and publishes nothing);
- `sp3-m3-check.sh --pr owner/repo#N`: the owner check for the Story and Calls views, run on a pull request of yours (Rust, TypeScript and Python files) with your own agent (it asks first, spends one turn to write the story and one to rewrite it, changes six settings and puts them back, makes you answer every request yourself, makes you push one small commit, and publishes nothing);
- `sp3-m2-check.sh --pr owner/repo#N`: the owner check for the 3D keyword view, run on a pull request of yours with your own agent (it asks first, spends a plan turn, one turn per diagram and the two keyword turns, changes five settings and puts them back, makes you answer every request yourself, and publishes and pushes nothing);
- `sp3-m1-check.sh --pr owner/repo#N`: the owner check for the diagrams of a change, run on a pull request of yours with your own agent (it asks first, spends a plan turn and one turn per diagram, changes four settings and puts them back, makes you answer every request yourself, makes you push the one commit it needs, and publishes nothing);
- `sp4-m1a-check.sh rzorzal/repo#N`: the owner check for the tests from the command line, run on a pull request of yours with your own agent (it asks first, spends one turn for the recipe, runs the tests in a container or Clúsia's sandbox, changes `tests.runner` for one step and puts it back, makes you answer the setup question yourself, and publishes nothing);
- `sp4-m1b-check.sh [rzorzal/blog#37]`: the owner check for the Tests tab and Config › Tests, run on a pull request of yours with your own agent (it asks first, makes you do every click yourself, approve every step yourself and run every test yourself, reads what the daemon says and compares it with the window, changes no setting, and publishes nothing);
- `sp4-m1c-check.sh [rzorzal/blog#37]`: the owner check for Run Function tests, run on a pull request of yours with your own agent (it asks first, makes you do every click yourself and approve every step yourself, runs nothing but the two `clusia tests` reads and the one `--run-cases` it asks before, puts back the setting it reads, discards the review only when you say yes, and publishes nothing);
- `sp4-m2b-check.sh [rzorzal/blog#37]`: the owner check for the QA cockpit's screen, run on a pull request of yours with your own agent (it asks first, makes you do every click, approval and run yourself, runs no scenario, benchmark or write itself (only the `--scenarios --json` reads, `daemon status` and `open`), compares what the daemon says with the window, changes no setting, discards the review only when you say yes, and publishes nothing);
- `sp4-m3a-check.sh [rzorzal/blog#37]`: the owner check for the system's engine and CLI (it asks first, spends one recipe turn, starts the PR's code in a container on 127.0.0.1 only, asks before allowing network, approves nothing for you, discards the review only when you say yes, and publishes nothing);
- `sp4-m3b-check.sh [rzorzal/clusia-sample-node#1]`: the owner check for the System sub-tab, run on a pull request of yours with your own agent (it asks first, makes you do every click, approval, start, send and toggle yourself, starts nothing, sends nothing, changes no setting, reads only `clusia system status --json`, `daemon status`, `open` and `docker port`/`docker ps`, discards the review only when you say yes, and publishes nothing);
- `sp4-m3c-check.sh [rzorzal/clusia-sample-node#1]`: the owner check for load tests, this PR vs main, from the terminal (it asks before each step, spends one load-writing turn, starts the PR's system and main's in containers on 127.0.0.1 only, sends load to those ports alone, approves nothing for you, discards the review only when you say yes, and publishes nothing);
- `flake-hunt.sh [RUNS]`: runs the suites that talk to a daemon over and over and names the tests that failed;
- `leak-check.sh`: runs the whole suite and fails if it leaves a `clusiad` running on a temporary home.

The window runs on demo data, with no daemon and nothing saved, with `target/debug/clusia-app --demo --dark`. Plans and specs live in the GitHub issues: the design spec is [#2](https://github.com/rzorzal/clusia/issues/2).

## Credits

Emoji graphics from [Twemoji](https://github.com/jdecked/twemoji), © Twitter, Inc. and other contributors, licensed under [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Resized for use in Clúsia. Emoji names and shortcodes from [emojibase](https://github.com/milesj/emojibase) (MIT). Fonts: Inter and JetBrains Mono (SIL OFL 1.1). GIF search is powered by [GIPHY](https://giphy.com/). The licences and links are also under Config › About.

## License

[Apache-2.0](LICENSE)
