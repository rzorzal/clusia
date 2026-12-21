# Troubleshooting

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

[Back to the README](../README.md)
