# Home, the tray and notifications

**What is waiting for you.** Home's and the tray's **Assigned** list starts with the pull requests whose review is requested from you or from a team of yours, the most recently requested first (sort **Requested**, the default; **Updated**, **Oldest**, **Repository** and **Number** are still a click away). Drafts come after the others. Then come two kinds of pull requests to follow up, open and updated in the last 14 days: the ones requested from a team of yours that GitHub handed to a teammate (*team · core*), and the ones you reviewed whose request is gone (*you approved*, *you requested changes*, *you commented*), with **new commits** when the author pushed after your review. The header's *N pull requests are waiting for you* counts the requests only, and the card reads *7 requested · 2 to follow up*. Config › Git server › **Team review requests** turns the team hand-offs off. A repository chip or the filter shows in the card header (*3 of 9 · site*) with **Show all** to clear both. This costs one GraphQL query per sync (request times, team hand-offs and your recent reviews), plus one for your teams once per sign-in; your teams need the `read:org` scope, without which only public team memberships count.

**Your review activity.** Home's heatmap counts every review you submitted on GitHub over the last 6 months, wherever you wrote it: days with a review published with Clúsia are full green, days whose reviews were all done elsewhere a lighter green, and hovering a day reads like *Dec 12 · 3 reviews · 2 via Clúsia*. **Reviews this week** shows the total with Clúsia's share beneath, the line under the heatmap gives Clúsia's share over the 6 months, and **Average time to review** stays Clúsia's own (only Clúsia knows when you first opened a review). The history is one read-only GraphQL query (your `contributionsCollection`'s pull request reviews) made after a sync at most every 15 minutes, or every poll interval when that is longer, and kept in `review_history.json`; nothing is written to GitHub and no marker is added to your reviews. A review counts as *via Clúsia* when its URL matches one Clúsia published. Until the history arrives (first sync, offline or signed out) Home shows Clúsia's own reviews, as before. `clusia activity` prints the same split.

**What the agent spent.** Every chat, check, audit, diagram, Story and test turn runs on your own agent account, so Clúsia keeps a meter: turns, tokens and cost for each turn, each review and each week (this week since Monday, and the last 7 days). The numbers are only the ones your agent reports. Claude Code reports tokens and cost, Codex reports tokens, and a custom command reports nothing yet; a number that was not reported shows as *not reported*, never as zero, and no price is estimated. The review's Agent panel shows what that review spent, Config › Harness and the tray show the week, and `clusia usage [--review owner/repo#n]` prints the week and each turn of a review. The log is `usage.jsonl` in Clúsia's folder.

<p align="center"><img src="assets/sp1-m4-popover.png" alt="The Clúsia menu bar popover in light and dark mode: activity heatmap, counters, search, repository chips and paginated pull request lists" width="640"></p>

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

<p align="center"><img src="assets/sp1-m6-config-notifications-light.png" alt="Config › Notifications: for each event, whether it reaches the tray, macOS and plays a sound, the sound, Do not disturb hours and weekdays, Follow macOS Focus, Group bursts and the macOS permission" width="720"></p>

[Back to the README](../README.md)
