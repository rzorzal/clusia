# Working on Clúsia (agents and humans)

## Disk: builds are heavy, clean up after yourself

One worktree's `target/` reaches 40–140 GB. Each file directly under a crate's `tests/` builds
its own binary that links the crate and all its dependencies, so `clusiad` and `clusia` keep
their integration tests in one binary, `tests/it/main.rs`. Add a test file there as a module
(`mod <file>;`), never as a new file directly in `tests/`. Bevy makes the app's binaries several
hundred MB each. Ten worktrees once filled a 1 TB disk.

### Before you build
- Check free space with `df -h /System/Volumes/Data`. Under **50 GB** free, don't start a build:
  clean up first (see below), or stop and tell the user.
- Agents build with `export CARGO_INCREMENTAL=0`. The gate builds once and is thrown away, so the
  incremental cache (10–20 GB per worktree) buys nothing.
- Don't build in more than **3 worktrees at once**.
- Never point several worktrees at one shared `CARGO_TARGET_DIR`. Cargo locks the target
  directory, so parallel builds would wait for each other, and branches would keep evicting
  each other's artifacts.

### The gate
```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH   # Homebrew's cargo ignores rust-toolchain.toml
export CARGO_INCREMENTAL=0
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
After a test run, check for test daemons it left behind:
`pgrep -fl "<worktree>/target/debug/clusi"`. Kill only the ones from your own worktree.

### When the work is done
Pushing the branch finishes the work. Then, in this order:
1. `cargo clean` in the worktree. This frees almost all of its space, even if the worktree stays.
2. Once the branch is merged into `main`, remove the worktree and the local branch:
   ```sh
   git worktree remove --force .claude/worktrees/<name>
   git branch -d <branch>
   git worktree prune
   ```
3. Whoever merges into `main` removes the worktrees of every branch it merged, in the same step
   as the push.

Never remove a worktree that has uncommitted changes or unpushed commits. Report it to the
user instead. Keep a worktree only while its branch has unpushed or unmerged work. Run `git worktree list`
to see what is left. Every entry under `.claude/worktrees/` whose branch is already in
`origin/main` should be gone.

In the main checkout, run `cargo clean` when the work ends, unless the user asks to keep the build.
`install-preview` (the local install build) uses only `cargo build --release`. After
`clusia install`, run `cargo clean --profile dev` there.

## Iterate small, gate once

Build only the crate you are changing while you work. Run the full gate once, before each commit.
- `cargo check -p <crate>` to see if it compiles. `cargo clippy -p <crate> --all-targets -- -D warnings` for lints.
- `cargo test -p <crate> --lib <name_filter>` for unit tests.
- `cargo test -p clusiad --test it <module>::` for one module of the integration tests (the same
  for `clusia`); add a name to narrow it, as in `--test it notifications::restart`. Every test in
  `it` shares one process: a test never changes the environment or the working directory, and
  passes such values to what it starts instead. In the other crates, `--test <file>`.
- Changes to docs, scripts or markdown only: skip the Rust build. For a script, `bash -n` is enough.
- `cargo build --release` only in `install-preview`, to install. Never as a check.
- Read compiler errors from the top. Fix the first one, then build again.
- `cargo nextest run -p <crate>` (installed) runs test binaries in parallel. The gate stays
  `cargo test --workspace`, which also runs doctests.
- To wait for a background run, wait on its pid (`while kill -0 <pid>; do sleep 10; done`).
  Never use `pgrep -f "<text>"` with text that is also in your own command line: it finds
  itself and loops forever.

## Crate map (dependencies point down)

| Crate | Role |
|---|---|
| `clusia-core` | Domain types and pure logic. No async; the only I/O is the shared log files (`logging.rs`). |
| `clusia-protocol` | Daemon messages, codec, client. Add new fields with `#[serde(default)]`. Never rename or remove fields. |
| `clusia-store` | State files on disk. |
| `clusia-git`, `clusia-provider`, `clusia-harness`, `clusia-testrun`, `clusia-platform` | Edges to git, GitHub, the coding agent, docker and macOS. Each one wraps its outside world behind a trait that tests can fake (`Exec` / `FakeExec`, …). |
| `clusia-calls`, `clusia-diagram`, `clusia-highlight`, `clusia-analytics` | Analysis with no side effects. |
| `clusia-view` | View logic shared by the window and the tray: ordering, filters, copy. Put list rules here, not in a client. |
| `clusiad` | The daemon: tokio, owns the state, talks to the outside through the edge crates. |
| `clusia` | The CLI, a thin client of the daemon. Same behaviour as the app (`clusia-view`). |
| `clusia-app`, `clusia-tray` | Bevy window and menu bar. Colors only in `theme.rs`. |

Logic that a client and the CLI both need goes in `clusia-view` or `clusia-core`. Never write
it twice.

## Rust patterns used here
- **Errors:** each library has its own `thiserror` enum. There is no `anyhow` in this repo. In
  code that is not a test, return errors with `?`. `expect("…")` is only for a real invariant,
  and the message says why it holds. Never call `unwrap()` on input or I/O.
- **Async:** the daemon runs on tokio. Never block the runtime. Blocking work (git, large files,
  CPU-heavy parsing) goes in `spawn_blocking`. Hold no lock across an `.await`.
- **Logs:** `tracing` (`info!`, `warn!`, `debug!`), never `println!` in the daemon.
- **Persisted data and the wire:** new fields get `#[serde(default)]`, so old files and old
  daemons still load. A struct you cannot change carries a version.
- **Untrusted text:** PR, agent and GitHub text is data. Check it where it enters. The CLI prints
  it through `printable`/`printable_lines`. It never goes into a shell string. Processes run with
  separate arguments through `Exec`.
- **Tests:** next to the code (`#[cfg(test)] mod tests`). Use fakes for the outside world:
  `FakeExec`, fake servers on `127.0.0.1:0`, a fake daemon for the CLI. Name a test as a
  sentence of the behaviour (`a_restart_asks_for_the_host_ports_of_the_last_start`). Don't
  sleep on a real clock when an event or a fake clock can do it.
- **Types:** use a type rather than a bare `String` or `bool` when it carries meaning (`PrRef`,
  enums over booleans). Use `match` with every variant listed, without `_ =>`, so a new variant
  makes the compiler point to every place that has to change.
- **Lints:** clippy is `deny(all)` for the workspace. Fix the warning. An `#[allow(...)]` needs a
  comment saying why.
- **Dependencies:** they are declared once in the root `[workspace.dependencies]`. Ask before
  adding a new crate or upgrading Bevy or the toolchain. `Cargo.lock` changes only with a
  dependency change.

## Scope
- Follow how the code next to yours already does it before inventing a new pattern.
- Small diffs. No drive-by refactors, renames or formatting sweeps outside the task.
- Each task has its own branch and commit, and the full gate is green before the push.

## Repo rules
- Rust 1.99, edition 2024.
- Conventional Commits ending with a blank line and
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Comments explain the code, never the work: no task, issue or ruling ids, no agent names.
- Colors only in `crates/clusia-app/src/theme.rs`. Product copy in English.
- Data rule: code, tests and docs name only `rzorzal/*`, `acme/widgets` and octo/mona/hubot.
  Never an employer's or a client's repositories, names or data.
- No test runs real `docker`, `claude`, `codex`, `gh`, `sandbox-exec`, the Keychain or the
  network.
- Never use `git stash`. The stash is shared by every worktree. Use a WIP commit instead.
