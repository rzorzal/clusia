# SP4 · M3d: how the renders differ from the mockups

The renders are `docs/assets/sp4-m3d-cockpit-load{,-main}-{light,dark}.png`, made with
`clusia-app --demo --scene cockpit-load[-main] [--light|--dark] --screenshot <png>`. The mockups
are `docs/mockups/sp4/png/{,Dark-}Cockpit-load.png` (source `docs/mockups/sp4/src/cockpit-load.html`).
`cockpit-load-main` has no board: it is the same screen with main's system not started. These
differences are known and accepted:

| Where | Mockup | Render | Why |
|---|---|---|---|
| Window size and chrome | 1280 × 800 with the macOS title bar | 1280 × 726, the app's tab bar and Config button | the screenshot is the app's own surface |
| The chart | **Latency and memory during the run**: p95 and memory, this PR solid and main dashed | **Memory and CPU during the run**, the median round of each side | the daemon samples memory and CPU per round; it sends no per-second latency, so there is no honest p95 line |
| Suggest as a test | a link right of the run button | not drawn | a load test is not a scenario the author can add to a comment |
| LOAD group: `GET /oauth/status` | "new on this PR · PR only" | "not run" | the endpoints file does not say whether an endpoint is new, and main runs the same recipe |
| LOAD group: endpoints | the load tests only | the load tests, then a **Write** row for each changed endpoint without one (`DELETE /oauth/token/{id}` in the demo) and **+ Write load tests with Claude Code** | an endpoint without a load test is one click from one |
| Request: headers | no header row | one row per header of the load test (`content-type` in the demo) | the form draws every header the test has; names are fixed, values are edited |
| Request: body | `{grant type}` placeholders | `{{grant_type}}` placeholders, cut at the field's edge | the core's template syntax, with the input's name |
| The item's head | the title and the path | the title, the path, **Remove**, and **Ask Claude Code to write it again** under the limits | a load test can be removed or written again from the window |
| Under the run button | "both systems up · about 2 min" | the same, and a line **Main's system · Running** with **■ Stop** | main's system is started and stopped from the cockpit |
| Latency p99 | grey, "—" | in the body tone, "≈" | the demo's p99 has enough rounds for a verdict |
| Errors | "41 × 503 token store busy (this PR) · 0 on main" under the charts | the errors card under the charts, below the fold at 726 px | the center scrolls; the chart is drawn first |
| The comparison card | fits the column | scrolls when the window is short | seven rows push the copilot's input out of a 640 px window |
| QA copilot | one answer | the demo's question, answer and a scenario suggestion, with **Explain this result** and **What should I try next?** | the demo copilot's thread, shared with the scenario scene |
| Buttons, fields, checkboxes | the mockup's drawn ones, 28 px | the kit's, 30 px | one set of controls for the app |
| Dark theme | raised blocks and thin borders | the card's own surface and the kit's tints | the dark theme's surface steps |
