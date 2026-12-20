# Working on Clúsia (agents and humans)

## Disk: builds are heavy, clean up after yourself

One worktree's `target/` reaches 40–140 GB. The workspace has more than 70 integration test
binaries (46 in `clusiad`), and each one links the daemon and its dependencies. Bevy makes the
app's binaries several hundred MB each. Ten worktrees once filled a 1 TB disk.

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

Keep a worktree only while its branch has unpushed or unmerged work. Run `git worktree list`
to see what is left. Every entry under `.claude/worktrees/` whose branch is already in
`origin/main` should be gone.

The main checkout's `target/` stays, but run `cargo clean` there once in a while.
`install-preview` (the local install build) uses only `cargo build --release`. After
`clusia install`, run `cargo clean --profile dev` there.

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
