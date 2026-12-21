#!/usr/bin/env bash
# Owner check for the System sub-tab of the Tests tab: it opens the window on demo data for four
# scenes, then on your own pull request (rzorzal/*); it refuses every other owner. The pull
# request's code runs on this Mac, in a container you approve. You click everything (Start,
# Approve, Send, Stop, the network toggle): the script starts nothing, approves nothing, sends
# nothing and toggles nothing. The only commands it runs are the `clusia system status <pr>
# --json` reads, `clusia daemon status`, `clusia open <pr>`, `docker port` and `docker ps` reads
# and, only when you say yes, the discard of the review. It changes no setting and publishes
# nothing to GitHub.
#
#   scripts/sp4-m3b-check.sh [rzorzal/clusia-sample-node#1]    run the check (asks first)
#   scripts/sp4-m3b-check.sh --list               print the steps and exit
#
# Needs Clúsia installed (clusia and clusia-app on the PATH, or CLUSIA_APP set to the window's
# binary), signed in to GitHub, an agent set up in Config › Harness, Docker or Colima running,
# and a review whose tests are already generated. If the pull request already has a review of
# yours on this Mac, its draft is lost at the end when you let the script discard it.
set -u

PR=""
OWNER=""
REPO=""
NUMBER=""
KEY=""
LIST=0
passed=0
failed=0
APP_PID=""
ERR="$(mktemp -t sp4-m3b-check.XXXXXX)" || {
  echo "Cannot create a temp file." >&2
  exit 1
}

# Ends the demo window the script started, and removes the temp file.
cleanup() {
  if [ -n "$APP_PID" ]; then kill "$APP_PID" 2>/dev/null; fi
  if [ -n "$ERR" ]; then rm -f "$ERR" "$ERR".*; fi
}
trap 'cleanup' EXIT
trap 'exit 130' INT TERM HUP

STEPS=(
  "demo-idle: system-idle shows Not started, the FROM THE RECIPE card and the endpoints with no Send"
  "demo-running: system-running shows the ports as links, ■ Stop / Restart, Where to test with a curl and the POST's result, and the logs following"
  "demo-unhealthy: system-unhealthy shows amber, the WHAT RAN block, Ask Claude Code why and the postgres log"
  "demo-setup: system-setup shows 'Start the system for #123' with SETUP and SYSTEM and Approve and start"
  "open: your real review opens on Tests › System; it shows Not started (or names what is missing) and matches clusia system status --json"
  "plan: click ▶ Start the system; the plan opens as 'Start the system for #N' with SETUP and SYSTEM (start, health, ports, variables, network, endpoints); you read it"
  "approve-start: click Approve and start; the setup runs, then the stages, then Running (or Unhealthy) with the ports; status --json agrees"
  "loopback: a port link opens your browser on http://127.0.0.1:<port>; docker port of the forwarder shows only 127.0.0.1"
  "curl: click Copy curl and paste it in a terminal; it answers"
  "send: click Send on an endpoint; status, time, headers and a bounded body show; then Send and at once ■ Stop: the stop lands within a few seconds, not after the Send"
  "logs: the logs follow; click Restart; the new run's lines appear from the top (the follow did not go silent); Copy copies the shown lines"
  "network: turn Outbound network on (the confirmation says the code can reach the internet and that it restarts), then off"
  "edit-guard: change start in .clusia/recipe.toml by hand; the card says NOT APPROVED and ▶ Start the system opens the plan again"
  "quit: start it and quit the window; after 10 s status --json says it stopped when Clúsia quit; start again, quit and relaunch within 10 s: it is still running"
  "end: discard the review (asks); no clusia-system container or network is left"
)

say() { printf '\n%s\n' "$1"; }
pass() { passed=$((passed + 1)); printf '  PASS  %s\n' "$1"; }
fail() { failed=$((failed + 1)); printf '  FAIL  %s\n' "$1"; }

check() {
  local what="$1"
  shift
  if "$@" >/dev/null 2>"$ERR"; then pass "$what"; else fail "$what"; sed 's/^/        /' "$ERR"; fi
}

yes_or_no() {
  local answer
  read -r -p "  ? $1 [y/n] " answer || answer=n
  case "$answer" in y | Y | yes) return 0 ;; *) return 1 ;; esac
}

ask() {
  if yes_or_no "$1"; then pass "$1"; else fail "$1"; fi
}

# Waits for you to finish what the step needs.
pause() {
  local ignored
  read -r -p "  ... $1 (press Enter when done) " ignored || true
}

# Asks before a step that spends or changes something; a no ends the check there.
go_on() {
  local answer
  printf '  Next: %s\n  Continue? [y/N] ' "$1"
  read -r answer || answer=n
  case "$answer" in
    y | Y | yes) return 0 ;;
    *)
      echo "  Stopped before: $1"
      exit 1
      ;;
  esac
}

usage() {
  echo "usage: $0 [--list | rzorzal/repo#N]" >&2
}

# Whether the system's JSON view holds `$1` (spaces and newlines removed).
status_has() {
  clusia --json system status "$PR" 2>/dev/null | tr -d ' \n' | grep -q "$1"
}

status_is_up() {
  status_has '"state":"\(running\|unhealthy\)"'
}

status_is_running() {
  status_has '"state":"running"'
}

# No container or network of this review's system is left, when this Mac has Docker to ask.
no_system_object() {
  command -v docker >/dev/null 2>&1 || return 0
  [ -z "$(docker ps -aq --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ] \
    && [ -z "$(docker network ls -q --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ]
}

system_names() {
  docker ps --format '{{.Names}}' --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null
}

# The forwarder's name.
fwd_name() { system_names | grep -- '-fwd$' | head -1; }

# Every published port of the forwarder `$1` is on 127.0.0.1.
only_loopback() {
  local fwd="$1" mapped
  [ -n "$fwd" ] || return 1
  mapped="$(docker port "$fwd" 2>/dev/null)"
  [ -n "$mapped" ] || return 1
  ! printf '%s\n' "$mapped" | grep -qv '127.0.0.1:'
}

# Opens the window on one demo scene, and ends it when you press Enter.
demo_scene() {
  "${CLUSIA_APP:-clusia-app}" --demo --scene "$1" >/dev/null 2>&1 &
  APP_PID=$!
  sleep 2
  pause "look at the window, then close this scene"
  kill "$APP_PID" 2>/dev/null
  wait "$APP_PID" 2>/dev/null
  APP_PID=""
}

while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1 ;;
    -*) usage; exit 2 ;;
    *) [ -z "$PR" ] || { usage; exit 2; }; PR="$1" ;;
  esac
  shift
done

if [ "$LIST" = 1 ]; then
  printf '%s\n' "${STEPS[@]}"
  exit 0
fi
[ -n "$PR" ] || PR="rzorzal/clusia-sample-node#1"
if ! [[ "$PR" =~ ^([A-Za-z0-9-]+)/([A-Za-z0-9._-]+)#([0-9]+)$ ]]; then
  usage
  exit 2
fi
OWNER="${BASH_REMATCH[1]}"
REPO="${BASH_REMATCH[2]}"
NUMBER="${BASH_REMATCH[3]}"
KEY="${OWNER}~${REPO}~${NUMBER}"

if [ "$OWNER" != rzorzal ]; then
  echo "This check runs the pull request's code on your Mac, so it takes only your own" >&2
  echo "pull requests (rzorzal/*), never anyone else's." >&2
  exit 2
fi

echo "This opens the Clúsia window on demo data for four scenes, then on your own pull request $PR."
echo "The pull request's code runs on this Mac in a container you approve. You click everything:"
echo "Start, Approve, Send, Stop and the network toggle. The script starts nothing, approves"
echo "nothing, sends nothing and toggles nothing: it only reads 'clusia system status $PR --json',"
echo "'clusia daemon status', 'docker port' and 'docker ps', and runs 'clusia open $PR'. It changes"
echo "no setting, asks before it discards the review of $PR on this Mac at the end, and publishes"
echo "nothing to GitHub."
printf 'Continue? [y/N] '
read -r answer || answer=n
case "$answer" in y | Y | yes) ;; *) exit 1 ;; esac

DEMOS=(system-idle system-running system-unhealthy system-setup)
for i in 0 1 2 3; do
  say "${STEPS[$i]}"
  go_on "open the window on ${DEMOS[$i]} (demo data, nothing is sent)"
  demo_scene "${DEMOS[$i]}"
  ask "You saw what the step says"
done

say "${STEPS[4]}"
command -v clusia >/dev/null 2>&1 || { fail "clusia is on the PATH"; exit 1; }
check "the daemon answers" clusia daemon status
go_on "open $PR in the window (a real review on this Mac)"
check "the review opens" clusia open "$PR"
pause "wait until the review is ready, open its Tests tab and click System"
if status_has '"support":"no_system"'; then
  say "This recipe has no [system] section, so the steps that need a system are skipped."
  ask "The System sub-tab says \"This recipe has no [system] section\""
  HAS_SYSTEM=0
else
  HAS_SYSTEM=1
  check "the daemon says Not started" status_has '"state":"not_started"'
  ask "The window shows Not started (or names what is missing), as the daemon does"
fi

if [ "$HAS_SYSTEM" = 1 ]; then
  say "${STEPS[5]}"
  pause "click ▶ Start the system and read the plan (do not approve yet)"
  ask "The plan says 'Start the system for #$NUMBER' with SETUP and SYSTEM: start, health, ports, variables, network, endpoints"

  say "${STEPS[6]}"
  go_on "click Approve and start in the window (runs the pull request's code in a container on this Mac)"
  pause "click Approve and start and wait for Running or Unhealthy"
  check "the daemon says it is up" status_is_up
  ask "The window showed the setup, the stages, then Running (or Unhealthy) with the ports"

  say "${STEPS[7]}"
  pause "click a port link"
  ask "Your browser opened http://127.0.0.1:<port>"
  check "the forwarder publishes on 127.0.0.1 only" only_loopback "$(fwd_name)"
  if command -v docker >/dev/null 2>&1; then
    docker port "$(fwd_name)" 2>/dev/null | sed 's/^/        /'
  fi

  say "${STEPS[8]}"
  pause "click Copy curl and run it in another terminal"
  ask "The curl answered"

  say "${STEPS[9]}"
  go_on "click Send in the window (one request to the system's port on 127.0.0.1)"
  pause "click Send on an endpoint"
  ask "Status, time, headers and a body cut at 40 lines showed"
  go_on "click Send and at once ■ Stop in the window"
  pause "click Send, then ■ Stop right away, and wait a few seconds"
  ask "The stop landed within a few seconds, not after the Send"
  check "the daemon says Stopped" status_has '"state":{"stopped"'

  say "${STEPS[10]}"
  go_on "start it again with ▶ Start the system, then click Restart"
  pause "start it, watch the logs follow, click Restart, then click Copy on the log"
  ask "The new run's lines appeared from the top, the follow kept going, and Copy copied the shown lines"

  say "${STEPS[11]}"
  go_on "turn Outbound network on in the window (the system's code may reach the internet until off)"
  pause "turn it on, read the confirmation, allow it, then turn it off"
  ask "The confirmation said the code can reach the internet and that it restarts; off was immediate"
  check "the network is off again" status_has '"network":false'

  say "${STEPS[12]}"
  pause "change start in .clusia/recipe.toml of the review's worktree by hand, then look at the System sub-tab"
  ask "The card says NOT APPROVED and ▶ Start the system opens the plan again"
  pause "put the line back as it was (or approve the plan again in the window)"

  say "${STEPS[13]}"
  go_on "start the system in the window and quit the window"
  pause "start it, wait for Running, quit the window, then wait 15 seconds"
  check "the daemon says it stopped when Clúsia quit" status_has '"why":"app_quit"'
  pause "open the window again, start the system, quit the window and open it again within 10 s"
  check "it is still running" status_is_running
  ask "The window shows it still running"
fi

say "${STEPS[14]}"
if yes_or_no "Discard the review of $PR on this Mac now"; then
  check "the review is discarded" clusia review discard "$PR"
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if no_system_object; then break; fi
    sleep 1
  done
  check "no system container or network is left" no_system_object
else
  echo "  Skipped: the review was kept."
fi

printf '\n%d passed, %d failed\n' "$passed" "$failed"
[ "$failed" = 0 ]
