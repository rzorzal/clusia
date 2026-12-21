#!/usr/bin/env bash
# Owner check for the QA cockpit's Load group: it opens the window on demo data for two scenes,
# then on your own pull request (rzorzal/*); it refuses every other owner. Load goes only to this
# review's systems on 127.0.0.1, which run the pull request's code (and main's) on this Mac in
# containers you approve. You click everything (Write, Start, Prepare main, Run, Stop, Reset,
# Remove): the script writes nothing, starts nothing, approves nothing and runs nothing. The only
# commands it runs are the `clusia system status <pr> [--main] --json` and `clusia tests <pr>
# --loads` reads, `clusia daemon status`, `clusia open <pr>`, `docker ps` reads and, only when you
# say yes, the discard of the review. It changes no setting and publishes nothing to GitHub.
#
#   scripts/sp4-m3d-check.sh [rzorzal/clusia-sample-node#1]    run the check (asks first)
#   scripts/sp4-m3d-check.sh --list               print the steps and exit
#
# Needs Clúsia installed (clusia and clusia-app on the PATH, or CLUSIA_APP set to the window's
# binary), signed in to GitHub, an agent set up in Config › Harness, Docker or Colima running, and
# a review whose recipe has a [system] section and whose changed endpoints were read. If the pull
# request already has a review of yours on this Mac, its draft is lost at the end when you let the
# script discard it.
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
ERR="$(mktemp -t sp4-m3d-check.XXXXXX)" || {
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
  "demo-load: cockpit-load shows LOAD · ON DEMAND · 2, POST /oauth/token with p95 +62% · worse than main, its request and load, the limits line, memory and CPU, This PR vs main with seven rows, and ▶ Run on this PR and main with 'both systems up · about 2 min'"
  "demo-load-main: cockpit-load-main shows the run off with 'Start main's system first' and Main's system · Not started with ▶ Start main's system"
  "open: your real review opens; Tests › QA cockpit shows LOAD · ON DEMAND with a Write link for each changed endpoint, and nothing was sent"
  "write: click + Write load tests with <agent>; the group says it is writing, then lists one load test per endpoint; clusia tests --loads agrees"
  "needs-system: select a load test; the run is off with 'Start the system first: load runs against a running system' and Open System; Open System goes to Tests › System"
  "edit: change connections to 0 (an error under the field, nothing saved), then to 20 and leave the field; clusia tests --loads shows 20 connections; Reset brings back 10"
  "run-pr: start the PR's system, come back, click ▶ Run on this PR; one round runs and the item shows its result"
  "main: tick Run on main too; the run is off until main's system runs; Prepare main (when asked) shows its SYSTEM section; ▶ Start main's system starts it; clusia system status --main agrees"
  "run-both: click ▶ Run on this PR and main; the rounds alternate, This PR vs main fills its seven rows and the verdict"
  "stop-main: click ■ Stop beside Main's system; the run turns off again with 'Start main's system first'"
  "remove: click Remove on a load test; it leaves the list and its endpoint gets a Write link again"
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

# Whether the JSON view of the system on side `$1` ("" or "--main") holds `$2` (spaces and
# newlines removed).
status_has() {
  # shellcheck disable=SC2086
  clusia --json system status "$PR" $1 2>/dev/null | tr -d ' \n' | grep -q "$2"
}

# Whether `clusia tests --loads` prints `$1`.
loads_have() {
  clusia tests "$PR" --loads 2>/dev/null | grep -qF -- "$1"
}

# No container or network of this review's systems is left, when this Mac has Docker to ask.
no_system_object() {
  command -v docker >/dev/null 2>&1 || return 0
  [ -z "$(docker ps -aq --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ] \
    && [ -z "$(docker network ls -q --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ]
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
  echo "This check runs the pull request's code on your Mac and sends load to it, so it takes" >&2
  echo "only your own pull requests (rzorzal/*), never anyone else's." >&2
  exit 2
fi

echo "This opens the Clúsia window on demo data for two scenes, then on your own pull request $PR."
echo "The pull request's code and main's run on this Mac in containers you approve, and load goes"
echo "only to them on 127.0.0.1. You click everything: Write, Start, Prepare main, Run, Stop, Reset"
echo "and Remove. The script writes, starts, approves and runs nothing: it only reads 'clusia system"
echo "status $PR [--main] --json', 'clusia tests $PR --loads', 'clusia daemon status' and 'docker"
echo "ps', and runs 'clusia open $PR'. It changes no setting, asks before it discards the review of"
echo "$PR on this Mac at the end, and publishes nothing to GitHub."
printf 'Continue? [y/N] '
read -r answer || answer=n
case "$answer" in y | Y | yes) ;; *) exit 1 ;; esac

DEMOS=(cockpit-load cockpit-load-main)
for i in 0 1; do
  say "${STEPS[$i]}"
  go_on "open the window on ${DEMOS[$i]} (demo data, nothing is sent)"
  demo_scene "${DEMOS[$i]}"
  ask "You saw what the step says"
done

say "${STEPS[2]}"
command -v clusia >/dev/null 2>&1 || { fail "clusia is on the PATH"; exit 1; }
check "the daemon answers" clusia daemon status
go_on "open $PR in the window (a real review on this Mac)"
check "the review opens" clusia open "$PR"
pause "wait until the review is ready, open its Tests tab and click Open the QA cockpit →"
ask "LOAD · ON DEMAND lists a Write link for each changed endpoint"

say "${STEPS[3]}"
go_on "click + Write load tests in the window (one turn of your agent on your account)"
pause "click + Write load tests with <agent> and wait for the list"
check "clusia tests --loads lists a load test" loads_have "not run"
ask "The group showed it was writing, then one load test per endpoint"

say "${STEPS[4]}"
pause "select a load test while this PR's system is not running, then click Open System"
ask "The run was off with 'Start the system first: load runs against a running system', and Open System went to Tests › System"

say "${STEPS[5]}"
pause "back in the cockpit, set connections to 0 and leave the field, then to 20 and leave the field"
ask "0 showed an error under the field"
check "clusia tests --loads shows 20 connections" loads_have "20 connections"
pause "click Reset"
check "Reset brought back 10 connections" loads_have "10 connections"

say "${STEPS[6]}"
go_on "start this PR's system and run one load round on it (load to 127.0.0.1 only)"
pause "start the system in Tests › System, come back to the cockpit and click ▶ Run on this PR"
check "this PR's system is running" status_has "" '"state":"running"'
ask "One round ran and the item shows its result"

say "${STEPS[7]}"
go_on "prepare main and start main's system (runs main's code in a container on this Mac)"
pause "tick Run on main too; approve Prepare main if it asks (read its SYSTEM section), then click ▶ Start main's system"
check "main's system is running" status_has "--main" '"state":"running"'
ask "Prepare main showed its SYSTEM section (if it asked), and the line read Main's system · Running"

say "${STEPS[8]}"
go_on "run the load on this PR and main (alternated rounds, about the minutes the button says)"
pause "click ▶ Run on this PR and main and wait for it to finish"
ask "This PR vs main shows p50, p95, p99, requests / s, errors, peak memory and CPU, and a verdict"

say "${STEPS[9]}"
pause "click ■ Stop beside Main's system"
check "main's system stopped" status_has "--main" '"state":{"stopped"'
ask "The run is off with 'Start main's system first'"

say "${STEPS[10]}"
pause "click Remove on a load test"
ask "It left the list and its endpoint got a Write link again"

say "${STEPS[11]}"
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
