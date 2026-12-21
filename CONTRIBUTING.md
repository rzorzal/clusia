# Contributing to Clúsia

Thanks for helping. Clúsia is a Rust workspace for macOS, licensed under [Apache-2.0](LICENSE);
what you contribute is under the same licence.

**Read [`AGENTS.md`](AGENTS.md) first.** It is written for people and coding agents alike, and
it is the rulebook: the crate map, the error, async and test patterns, the lints, how to keep
the disk from filling up, and the commit format. This file only gets you started.

## Where to start

- Issues labelled [`good first issue`](https://github.com/rzorzal/clusia/labels/good%20first%20issue)
  are small and self-contained. [`help wanted`](https://github.com/rzorzal/clusia/labels/help%20wanted)
  and [`documentation`](https://github.com/rzorzal/clusia/labels/documentation) are good next steps.
- The [project board](https://github.com/users/rzorzal/projects/1) and the issues labelled
  [`milestone`](https://github.com/rzorzal/clusia/labels/milestone) show what is planned.
- Found a bug? Open an issue with what you did, what you expected, what happened, and the
  relevant lines of `~/Library/Logs/Clusia/daemon.log`. Remove anything private first.
- For a larger change, open an issue to talk about it before you write the code.

## Build

You need macOS, Git, and [rustup](https://rustup.rs). The toolchain is pinned in
`rust-toolchain.toml`; rustup installs it on the first build. Homebrew's own `cargo` ignores
that file, so put rustup's first on your `PATH` if you have both.

```sh
git clone https://github.com/rzorzal/clusia.git
cd clusia
cargo check --workspace
```

The window runs on demo data, with no daemon and nothing saved:

```sh
cargo build -p clusia-app && target/debug/clusia-app --demo --dark
```

To install your build as the real app: `cargo run --release -p clusia -- install`.

Builds are heavy: one `target/` can reach tens of GB. Check your free space before a full
build, and run `cargo clean` when you are done. [`AGENTS.md`](AGENTS.md) has the details.

## The gate

Every change passes the same gate, which CI runs on each pull request:

```sh
export CARGO_INCREMENTAL=0
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

While you work, build and test only the crate you change (`cargo check -p <crate>`,
`cargo test -p <crate> --lib <filter>`), and run the full gate once before you commit.
Tests never call the real GitHub, `gh`, `docker`, `claude`, `codex`, `sandbox-exec`, the
Keychain or the network: they use the fakes next to the code.

**Website.** The site in `site/` has its own checks, with Node 22:

```sh
bash site/tools/gate.sh
```

**Docs only.** A change to markdown or a script needs no Rust build. For a script, `bash -n`.

## Pull requests

- One task per branch and per pull request. Keep the diff small: no drive-by refactors,
  renames or formatting sweeps.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org) (`fix(cli): …`,
  `feat(app): …`, `docs: …`).
- Product copy is in English. Colors live only in `crates/clusia-app/src/theme.rs`.
- Code, tests and docs name only the demo repositories `rzorzal/*`, `acme/widgets` and the users
  octo, mona and hubot. Never a real employer's or client's repositories or data.
- New dependencies, a Bevy upgrade or a toolchain change: ask in an issue first.
- Sign off every commit (`git commit -s`). See below.

## Developer Certificate of Origin

Clúsia uses the [Developer Certificate of Origin](https://developercertificate.org) (DCO), not a
contributor license agreement. By adding a `Signed-off-by: Your Name <you@example.com>` line to a
commit, you state that you wrote the change or otherwise have the right to submit it under the
project's license (Apache-2.0). `git commit -s` adds the line from your git `user.name` and
`user.email`. A check on every pull request fails when a commit lacks it. To fix a branch, run
`git rebase --signoff main` and push again with `--force-with-lease`.

## Owner checks

Some features need a real Mac, a real pull request and a person at the keyboard. These scripts
in `scripts/` walk through them; each asks before it does anything, and none publishes a review.

- `m6-check.sh`: install, launch and notifications (it stops the daemon and the tray);
- `sp2-m1-check.sh --pr owner/repo#N`: the agent chat, with your own Claude Code (it spends a little of your usage);
- `sp2-m2-check.sh --pr owner/repo#N`: agent permissions (it changes three settings and puts them back, and you answer every request yourself);
- `sp2-m3-check.sh`: the security and audit checks;
- `sp2-m4-check.sh`: the revalidation of saved reviews (you push the commits and publish yourself);
- `sp2-m5-check.sh`: Codex as the harness (also verifies that no hooks or MCP servers run);
- `sp2-m6-check.sh`: a custom command as the harness, with `examples/harness/echo.py` (it spends nothing);
- `sp3-m1-check.sh --pr owner/repo#N`: the diagrams of a change (a plan turn and one turn per diagram; it makes you push the one commit it needs);
- `sp3-m2-check.sh --pr owner/repo#N`: the 3D keyword view;
- `sp3-m3-check.sh --pr owner/repo#N`: the Story and Calls views (Rust, TypeScript and Python files; it makes you push one small commit);
- `sp4-m1a-check.sh rzorzal/repo#N`: the tests from the command line (one recipe turn; tests run in a container or Clúsia's sandbox);
- `sp4-m1b-check.sh [rzorzal/blog#37]`: the Tests tab and Config › Tests;
- `sp4-m1c-check.sh [rzorzal/blog#37]`: Run Function tests;
- `sp4-m2a-check.sh`: the QA cockpit's engine from the command line;
- `sp4-m2b-check.sh [rzorzal/blog#37]`: the QA cockpit's screen;
- `sp4-m3a-check.sh [rzorzal/blog#37]`: the system's engine and CLI (it spends one recipe turn, starts the PR's code in a container on 127.0.0.1 only, asks before allowing network and approves nothing for you);
- `sp4-m3b-check.sh [rzorzal/clusia-sample-node#1]`: the System sub-tab;
- `sp4-m3c-check.sh [rzorzal/clusia-sample-node#1]`: load tests, this PR vs main, from the terminal;
- `sp4-m3d-check.sh`: the QA cockpit's Load group in the window;
- `flake-hunt.sh [RUNS]`: runs the suites that talk to a daemon over and over and names the tests that failed;
- `leak-check.sh`: runs the whole suite and fails if it leaves a `clusiad` running on a temporary home.

Plans and specs live in the GitHub issues: the design spec is
[#2](https://github.com/rzorzal/clusia/issues/2).
