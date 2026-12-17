# SP4 · M3b: how the renders differ from the mockups

The renders are `docs/assets/sp4-m3b-system-<state>-{light,dark}.png`, made with
`clusia-app --demo --scene system-<state> [--light|--dark] --screenshot <png>`. The mockups are
`docs/mockups/sp4/png/{,Dark-}System-<state>.png` (`idle`, `running`, `unhealthy`, `setup`). The
Unhealthy board's source is `docs/mockups/sp4/src/system-failed.html`; its render is
`system-unhealthy`. These differences are known and accepted:

| Where | Mockup | Render | Why |
|---|---|---|---|
| Window size | 1280 × 800 with the macOS title bar | 1280 × 726, the window's content | the screenshot is the app's own surface; the two columns scroll, so the bottom of the left column (the START COMMAND and WHAT RAN cards) sits below the fold |
| Window chrome | traffic lights and a narrower tab bar | the app's tab bar and Config button | the render is the real window |
| Review header | `rzorzal/clusia #123 feat: auth refresh` and the section tabs | the same, with the author line, the branch, the size, the checks, the section counts, Open in editor and View on GitHub | the review's header is drawn above every tab |
| Status bar | "Claude Code · session active", "Draft saved · 4 items" | "Claude Code · ready", the demo draft's counts and Show panel | the demo's session and draft |
| Open the QA cockpit → | a secondary button | the primary green button | the cockpit's entry is drawn by the sub-tab bar as it is on every Tests sub-tab |
| Demo head | `At 8f3c21d` | `At 9be1d07` | the demo review's head commit |
| Running: the curl | `-d 'grant_type=…'` | `--data-raw 'grant_type=…'` | Clúsia's `curl_command` builds the body as `--data-raw`, so a body starting with `@` is never read as a file |
| Running: the START COMMAND card | **Edit recipe** and **Ask Claude Code to fix the start** | **Edit recipe** only | there is nothing to fix on a running system: the daemon refuses a fix there |
| Running: the START COMMAND card's env | `DATABASE_URL` only | `DATABASE_URL` and `RUST_LOG` | the card lists every variable of the recipe |
| Running: the selected endpoint | the result line, then `body` | a **headers · 1** toggle between the result line and `body` | the headers of a Send are shown on demand |
| Running: ports | the port name bold, a rule between ports, underlined links | the port name in the body tone, no rules, the kit's link tone | the kit's rows and links |
| Idle: the network row | "off" | "off for this review" | the core's `network_text` says whose choice it is |
| Idle: the endpoints | no port, no "new", no selection; no Copy curl or Send | "· api", "· new" and the first endpoint selected; no Copy curl or Send (as the board), "start the system to send" | the rows are drawn the same in every state; the first endpoint is selected by default |
| Idle: FROM THE RECIPE | rows about 20 px apart and a rule above the network row | rows about 24 px apart, no rule | the kit's grid rows |
| Unhealthy: the line under the head | "GET /health on api answered 503 for 60 s. The system is still running; …" | "postgres exited · code 1. The system is still running; …" | a failure the daemon reports is named first; the health line is drawn when there is none |
| Unhealthy: the right column | the logs above "Where to test is waiting for a healthy system." | the waiting card above the logs | the column keeps one order in every state, so nothing moves when the health changes |
| Unhealthy: the network row | not drawn | the **Outbound network** toggle | the toggle is drawn while the system is live |
| Unhealthy: the postgres log | the last line in orange, a grey dot on the tab | every line in the log tone, an orange dot on the tab | log lines are untrusted text and are drawn in one tone; the tab's dot is the process's state |
| Setup: the SETUP row | `docker compose -p clusia-clusia-123 up -d postgres`, a `☑` mark, amber tint | `docker compose -p clusia-rzorzal-clusia-123 up -d postgres` on two lines, the kit's checkbox, the host row's tint | the compose project is named from the review's owner, repository and number; the kit's checkbox and the plan's host tint (in dark, the plan's own darker tint) |
| Setup: SYSTEM | Health "GET /health on api · up to 60 s"; no Services row | "GET /health on api, every 1 s, 60 s at most"; a **Services** row | the core's `plan_text` of the health check; the plan lists the services it starts |
| Setup: WHERE TO TEST | the ids and the note on one line | the ids joined " · " on one line and the note on the next | the card is 820 px wide, the note wraps |
| Setup: captions and rows | 12 px spaced captions, rows about 22 px | 11 px captions without spacing, rows about 24 px | the kit's caption and grid styles |
| Setup: the footer | **Edit recipe** underlined in the body tone, no rule | **Edit recipe** in the link tone, a rule above the footer | the plan modal's footer, shared with the Tests tab's plan |
| Buttons | 28 px | 30 px | the kit's button height |
| Checkboxes, toggles, segments and pills | the mockup's drawn ones | the kit's | one set of controls for the app |
| Modal scrim | a dark scrim over the whole window, empty cards behind | the app's scrim over the tab, with Tests › System readable under it | the app's modal scrim |
| Logs pane | no cap line, no scroll | "… k earlier lines not shown" when the pane holds more than 400 lines; Follow keeps the end in view | the pane's cap, and Follow's scroll to the end |
| Ports without a host port | no state shows it | "not published yet" | a port the engine has not mapped yet has no link |
| Offline and loading | no board | "Clúsia's daemon isn't running" and "Loading the system…" in one card | no mockup state shows them |
| Dark theme | raised blocks and thin borders | the card's own surface and the kit's tints | the dark theme's surface steps |

Fixed in the window while comparing: **▶ Start the system** now takes the card's width (it kept its
label's width); the logs card keeps 200 px when the endpoints fill the column, which then scrolls
(the Running render showed only the logs' tab row); and a failure message the daemon reports as a
phrase ends with a period before "The system is still running" (the two ran together).
