<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/clusia-mark-dark.svg">
    <img src="docs/assets/brand/clusia-mark.svg" alt="Clúsia" width="112">
  </picture>
</p>

<h1 align="center">Clúsia</h1>
<p align="center"><b>PR Reviews for Humans</b></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2F9E44" alt="License: Apache-2.0"></a>
  <a href="https://github.com/rzorzal/clusia/actions/workflows/ci.yml"><img src="https://github.com/rzorzal/clusia/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-macOS-1B1F1C" alt="Platform: macOS">
  <a href="https://rzorzal.github.io/clusia/"><img src="https://img.shields.io/badge/website-rzorzal.github.io%2Fclusia-2F9E44" alt="Website"></a>
</p>

Clúsia is a free, open-source macOS app that **runs the pull request you are reviewing** (its tests, its system and a load test against main) while your own AI agent reads it with you, and then publishes your review to GitHub.

- **It runs the change, not just reads it.** The pull request's own tests run isolated, in a container or a macOS sandbox. Its system starts on `127.0.0.1` so you can call the endpoints it changed. The same load goes to this PR and to main, and *Better* or *Worse* shows only when the gap is larger than the noise. Nothing runs before you approve the exact commands.
- **Your agent, on your Mac.** Claude Code, Codex or a command of your own, on your own account: a summary when the review opens, a security check, an audit area by area, diagrams of the change and a chat. It reads, you decide: nothing joins your draft until you click.
- **A review you control.** Each pull request opens in a local worktree. Your draft comments follow the code when the author pushes again, and everything goes to GitHub as one review when you are ready.
- **Always at hand.** A menu bar tray, notifications, and a `clusia` CLI that does what the window does.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/sp4-m3d-cockpit-load-dark.png">
    <img src="docs/assets/sp4-m3d-cockpit-load-light.png" alt="The QA cockpit on the load test POST /oauth/token: its request and load, memory and CPU during the run, and This PR vs main with p95, errors and memory worse than main" width="820">
  </picture>
</p>

## Status

Clúsia is young and moves fast. What works today:

- reviews of GitHub pull requests, and of local branches ([local reviews](docs/local-review.md)), in their own worktrees, with drafts that follow the code and one published review;
- the agent with Claude Code, Codex or a custom command: summaries, chat, security checks, audits, diagrams, the Story and Calls views, and revalidation of a saved draft after new commits;
- the pull request's tests and the changed functions' cases, run in a container or Clúsia's `sandbox-exec` sandbox;
- the QA cockpit: scenarios, benchmarks, the PR's system and main's, and load tests compared with main;
- the menu bar tray, notifications, the CLI and the one-command install.

What to know first:

- **macOS only**, and **GitHub only**.
- **Built from source.** There are no prebuilt, signed or notarized binaries yet. The install script builds Clúsia on your Mac (about 5 minutes the first time) and signs it ad hoc, not with an Apple Developer ID.
- Starting a system and load tests need a Docker-compatible engine (Colima, OrbStack, Docker Desktop or Podman). Tests also run without one, in the local sandbox.
- Each agent feature is a turn on your own Claude Code or Codex account.

Progress is tracked on the [project board](https://github.com/users/rzorzal/projects/1) and in the [milestone issues](https://github.com/rzorzal/clusia/issues?q=is%3Aissue+is%3Aopen+label%3Amilestone).

<p align="center"><img src="docs/assets/clusia-tour.gif" alt="A short tour: Look first ranks the risky changes, the agent checks security, the PR's tests run isolated, the PR's system starts, a load test compares the PR with main, and the usage meter shows what the agent spent" width="720"></p>

## Try it in 5 minutes

Once Clúsia is installed (see [Install](#install)) and you are signed in to GitHub (your `gh` login works), try it on a sample pull request. Three small public repositories each have one open pull request to practise on:

| Pull request | What it is |
|---|---|
| [`rzorzal/clusia-sample-node#1`](https://github.com/rzorzal/clusia-sample-node/pull/1) | A token service on `node:http`: coalesce concurrent token requests per client |
| [`rzorzal/clusia-sample-python#1`](https://github.com/rzorzal/clusia-sample-python/pull/1) | A posts API: add `?include=comments` to `GET /posts/{id}` |
| [`rzorzal/clusia-sample-go#1`](https://github.com/rzorzal/clusia-sample-go/pull/1) | A link shortener: return the existing link when a URL is shortened again |

```sh
clusia open rzorzal/clusia-sample-node#1                                  # worktree, diff, and the agent's summary
clusia ask rzorzal/clusia-sample-node#1 "What could go wrong in this change?"
clusia tests rzorzal/clusia-sample-node#1 --generate                      # your agent writes the test recipe
clusia tests rzorzal/clusia-sample-node#1 --setup                         # shows every step and asks first
clusia tests rzorzal/clusia-sample-node#1 --run --near                    # the tests near the change, isolated
```

Everything above is also in the window: open the pull request from the `+` palette, then the **Agent**, **Security**, **Diagrams** and **Tests** tabs. With a container engine running, the Tests tab's **System** sub-tab starts the pull request's system, and the **QA cockpit**'s Load group compares it with main (`clusia system start …` and `clusia tests … --write-loads` / `--run-load SLUG --on-main` from the terminal; see [Running the change](docs/run-the-change.md)).

When you are done, throw the practice review away instead of publishing it:

```sh
clusia review discard rzorzal/clusia-sample-node#1
```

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
| `--version VERSION` | `CLUSIA_VERSION` | Downloads that release, such as `0.1.1`, instead of the latest (`latest`, the default) |
| `--dry-run` | `CLUSIA_DRY_RUN` | Prints every step and changes nothing |
| `--from-source` | `CLUSIA_FROM_SOURCE` | Builds from source instead of downloading the release |
| `--no-brew` | `CLUSIA_NO_BREW` | Builds from source directly, even when Homebrew is installed |
| `--no-open` | `CLUSIA_NO_OPEN` | Does not open the app at the end |
| `--ref REF` | `CLUSIA_REF` | Builds a branch or tag instead of `main` |

Through the pipe, pass options after `bash -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash -s -- --no-brew
curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash -s -- --version 0.1.1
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

## What it does

| | |
|---|---|
| **[Running the change](docs/run-the-change.md)** | The Tests tab, Run Function tests, the QA cockpit (scenarios, benchmarks, main), starting the system, and load tests against main. What you approve, the isolation and its limits. |
| **[The agent](docs/agent.md)** | The chat, permissions and the sandbox, security and audits, diagrams and the 3D keyword view, Story and Calls, revalidation, Codex and custom commands. |
| **[Home, the tray and notifications](docs/home-and-tray.md)** | What is waiting for you, your review activity, what the agent spent, and which events notify you. |
| **[Local reviews](docs/local-review.md)** | A branch on this Mac reviewed like a pull request, never sent to GitHub. |
| **[The `clusia` command](docs/cli.md)** | Every command with its flags and exit codes. |
| **[Troubleshooting](docs/troubleshooting.md)** | Notifications, the agent, checks, revalidation and container engines. |

<p align="center"><img src="docs/assets/sp1-m5b-review-light.png" alt="The Clúsia review screen: PR header, sections, a syntax-highlighted diff with a thread and a draft comment, and the draft panel" width="720"></p>

<p align="center"><img src="docs/assets/sp2-m3-security-light.png" alt="The Clúsia review's Security tab: three findings with a high, a medium and a low badge, the high one with a code suggestion, Add to draft, Edit first and Dismiss, and the medium one already in the draft" width="720"></p>

<p align="center"><img src="docs/assets/sp4-m3b-system-running-light.png" alt="The System sub-tab with the system running: the ports as 127.0.0.1 links, Stop and Restart, the curl of POST /oauth/token with its result, and the logs" width="720"></p>

More screens, in light and dark, are on [the website](https://rzorzal.github.io/clusia/screens.html).

## Everyday commands

Add `--json` for machine-readable output; `clusia --help` lists the rest, and [`docs/cli.md`](docs/cli.md) describes every command.

| Command | What it does |
|---|---|
| `clusia prs [--assigned] [--mine]` | List the pull requests waiting for your review, and the ones you opened |
| `clusia open owner/repo#123` | Refresh, prepare the worktree and show what is new |
| `clusia ask owner/repo#123 "Is the lock needed?"` | Ask the review's agent; the answer streams |
| `clusia check owner/repo#123 [--security\|--audit]` | Run the security check, the audit or both and print the findings |
| `clusia tests owner/repo#123 [--generate] [--setup] [--run [--near]]` | Write the test recipe, approve its setup, run the tests |
| `clusia system start owner/repo#123 [--main]` | Start the pull request's system (or main's) on `127.0.0.1` |
| `clusia review comment owner/repo#123 src/lib.rs:42 "text"` | Add a line comment to the draft |
| `clusia review publish owner/repo#123 --verdict approve` | Publish the draft as one review |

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

**Privacy:** your GitHub token comes from `gh` or the macOS Keychain and never appears in logs or output, and it never reaches the agent or a test run. Clúsia itself talks to GitHub and, if you add a key, to Giphy. The agent is your own Claude Code or Codex, which talks to its provider under your account, and a test setup step you approve may use the network (pulling an image, installing dependencies). Your own clone is never checked out or branched: Clúsia only adds refs under `refs/clusia/` and works in separate worktrees.

Something not working? See [Troubleshooting](docs/troubleshooting.md).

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

## How it is built

Clúsia is a Rust workspace with four programs that talk over a local Unix socket:

| Program | What it does |
|---|---|
| `clusiad` | The background service. It syncs with GitHub, manages worktrees, keeps review drafts, runs the agent, the tests and the systems, and publishes reviews. It is the only part that holds state or secrets. |
| `clusia-tray` | The menu bar icon and popover (native AppKit). It is the app you open (Clusia.app), the only part that posts notifications, and it keeps the daemon running. |
| `clusia-app` | The main window (Bevy): Home, Config and the review screen (the diff in Unified, Split, Story or Calls, rich-text comments, the agent's tabs, Diagrams, Tests and the QA cockpit, and finalize), plus a first run for a new machine. Opening it starts the daemon if needed, and a second launch brings the open window forward. |
| `clusia` | The command-line interface. |

[`AGENTS.md`](AGENTS.md) maps the crates. [`docs/daemon.md`](docs/daemon.md) covers the daemon, and [`docs/harness-protocol.md`](docs/harness-protocol.md) the protocol a custom agent command speaks.

## Free, for good

Every feature of Clúsia is free and Apache-2.0, and nothing free will ever move behind a payment. Money can buy a person's time (onboarding, priority answers, training), never a capability. The full promise is in [`PROMISE.md`](PROMISE.md). If Clúsia saves you time, you can [sponsor it on GitHub](https://github.com/sponsors/rzorzal).

## Contributing

Issues and pull requests are welcome. [`CONTRIBUTING.md`](CONTRIBUTING.md) says how to build, how to run the gate and where to start; [`AGENTS.md`](AGENTS.md) has the rules the code follows. The window runs on demo data, with no daemon and nothing saved, with `target/debug/clusia-app --demo --dark`.

## The name and the mark

*Clusia* is a genus of tropical American plants, named after the 16th-century botanist Carolus Clusius, who was known for describing plants with great care. In Brazil, *Clusia fluminensis* grows on the restinga, the sandy coast where salt, wind and strong sun leave little else standing. It manages with thick, waxy leaves and with a kind of photosynthesis that takes in air at night to save water.

One of its relatives, *Clusia rosea*, is known as the **autograph tree**: whatever you write on its leaves stays there, without harming the plant. That is what a good review does. It leaves a clear, lasting note on someone else's work and makes it stronger.

The mark is that leaf. The two written lines are review comments, and the orange point is the one thing that still needs attention. The colors carry the same meaning in the app: green for additions and approval, orange for removals and risk.

<p align="center"><img src="docs/assets/brand/overview.png" alt="The Clúsia mark on light and dark backgrounds, the app icon, and the menu bar icon with and without the new-activity dot" width="720"></p>

Brand files (SVG, menu bar templates at 1× and 2×, app icon `.icns`) live in [`docs/assets/brand`](docs/assets/brand). The accent colors are green `#2F9E44` / `#4CC35F` and orange `#D9572B` / `#F07A4A` (light / dark surfaces).

## Credits

Emoji graphics from [Twemoji](https://github.com/jdecked/twemoji), © Twitter, Inc. and other contributors, licensed under [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Resized for use in Clúsia. Emoji names and shortcodes from [emojibase](https://github.com/milesj/emojibase) (MIT). Fonts: Inter and JetBrains Mono (SIL OFL 1.1). GIF search is powered by [GIPHY](https://giphy.com/). The licences and links are also under Config › About.

## License

[Apache-2.0](LICENSE)
