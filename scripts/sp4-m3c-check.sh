#!/usr/bin/env bash
# Owner check for load tests, this PR vs main, from the command line, on a pull request of
# yours (rzorzal/*). It refuses every other owner. It starts the pull request's system and
# main's system in containers of the engine you already have, with ports on 127.0.0.1 only,
# and sends load to those ports alone. It approves nothing for you (each approval is a question
# you answer at the terminal), installs nothing, starts no engine, changes no setting, removes
# no Docker object itself and publishes nothing to GitHub. It discards the review only when you
# say yes.
#
#   scripts/sp4-m3c-check.sh [rzorzal/clusia-sample-node#1]    run the check (asks first)
#   scripts/sp4-m3c-check.sh --list               print the steps and exit
#
# Needs Clúsia installed (clusia on the PATH, signed in to GitHub), an agent set up in
# Config › Harness, Docker or Colima running, and a pull request whose recipe has a [system]
# and whose change touches an endpoint. If the pull request already has a review of yours on
# this Mac, its draft is lost at the end when you let the script discard it.
set -u

PR=""
OWNER=""
REPO=""
NUMBER=""
KEY=""
LIST=0
SLUG=""
passed=0
failed=0
ERR="$(mktemp -t sp4-m3c-check.XXXXXX)" || {
  echo "Cannot create a temp file." >&2
  exit 1
}

# Set once the check starts a side's system, cleared when that system is stopped.
PR_STARTED=0
MAIN_STARTED=0

drop_err() {
  if [ -n "$ERR" ]; then rm -f "$ERR" "$ERR".*; fi
}

# However the script ends, a system it started and did not stop is stopped, and it says so.
finish_up() {
  if [ "$MAIN_STARTED" = 1 ]; then
    echo "Stopping main's system this check started (clusia system stop $PR --main)"
    clusia system stop "$PR" --main >/dev/null 2>&1 || echo "  It could not be stopped; stop it with: clusia system stop $PR --main"
  fi
  if [ "$PR_STARTED" = 1 ]; then
    echo "Stopping the system this check started (clusia system stop $PR)"
    clusia system stop "$PR" >/dev/null 2>&1 || echo "  It could not be stopped; stop it with: clusia system stop $PR"
  fi
  drop_err
}
trap 'finish_up' EXIT
# clusia exits 130 on a Ctrl-C by status, not by the signal; the script ends instead.
trap 'exit 130' INT TERM HUP

STEPS=(
  "open: the review opens; clusia system status lists the changed endpoints, or says why there are none"
  "write: clusia tests --write-loads; clusia tests --loads lists one item per changed endpoint with its mode and \"not run\""
  "refused: clusia tests --run-load before any system runs is refused with \"Start the system first\""
  "start: clusia system start, then clusia system start --main (main prepared with its own approval); both Running"
  "main-names: docker ps shows main's containers with -main in their names, ports on 127.0.0.1 only"
  "single: clusia tests --run-load <slug> streams one round on this PR and exits 0"
  "compare: clusia tests --run-load <slug> --on-main streams alternated rounds (this PR, main, ...) and prints the rows and the verdict"
  "stop: Ctrl-C during a comparison exits 130 and no verdict is given"
  "main-down: stop main's system, then --on-main is refused with \"Start main's system first\""
  "end: stop both systems; discard the review; no clusia-system container or network is left"
)

say() { printf '\n%s\n' "$1"; }
pass() { passed=$((passed + 1)); printf '  PASS  %s\n' "$1"; }
fail() { failed=$((failed + 1)); printf '  FAIL  %s\n' "$1"; }

check() {
  local what="$1"
  shift
  if "$@" >/dev/null 2>"$ERR"; then
    pass "$what"
  else
    fail "$what"
    sed 's/^/        /' "$ERR"
    return 1
  fi
}

yes_or_no() {
  local answer
  read -r -p "  ? $1 [y/n] " answer || answer=n
  case "$answer" in y | Y | yes) return 0 ;; *) return 1 ;; esac
}

ask() {
  if yes_or_no "$1"; then pass "$1"; else fail "$1"; fi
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

# Whether a side's JSON view holds `$2` (spaces and newlines removed); `$1` is "" or "--main".
status_has() {
  clusia --json system status "$PR" $1 2>/dev/null | tr -d ' \n' | grep -q "$2"
}

# A load run refused with `$2`; `$1` is "" or "--on-main".
load_refused_with() {
  local said
  said="$(clusia tests "$PR" --run-load "$SLUG" $1 2>&1)" && return 1
  printf '%s\n' "$said" | grep -qF "$2"
}

# No container or network of this review's systems is left, when this Mac has Docker to ask.
no_system_object() {
  command -v docker >/dev/null 2>&1 || return 0
  [ -z "$(docker ps -aq --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ] \
    && [ -z "$(docker network ls -q --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null)" ]
}

# Main's containers run with -main in their names, and its forwarder publishes on 127.0.0.1 only.
main_named_and_loopback() {
  local fwd mapped
  fwd="$(docker ps --format '{{.Names}}' --filter label=io.clusia.kind=system --filter "label=io.clusia.review=$KEY" 2>/dev/null | grep -- '-main' | grep -- '-fwd$' | head -1)"
  [ -n "$fwd" ] || return 1
  mapped="$(docker port "$fwd" 2>/dev/null)"
  [ -n "$mapped" ] || return 1
  ! printf '%s\n' "$mapped" | grep -qv '127.0.0.1:'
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
  echo "This check runs the pull request's code and main's on your Mac, so it takes only your" >&2
  echo "own pull requests (rzorzal/*), never anyone else's." >&2
  exit 2
fi

echo "This opens a real review of $PR and drives load tests from the terminal: one agent turn of"
echo "YOUR agent writes the load tests, the pull request's system and main's system run in"
echo "containers of the engine you already have, with ports on 127.0.0.1 only, and load goes to"
echo "those ports alone. Every approval is a question you answer at the terminal; the script"
echo "approves nothing. It installs nothing, starts no engine and changes no setting. It asks"
echo "before each step, and before it discards the review of $PR on this Mac at the end. It"
echo "publishes nothing to GitHub."
printf 'Continue? [y/N] '
read -r answer || answer=n
case "$answer" in y | Y | yes) ;; *) exit 1 ;; esac

say "${STEPS[0]}"
command -v clusia >/dev/null 2>&1 || { fail "clusia is on the PATH"; exit 1; }
check "the review opens" clusia open "$PR"
clusia system status "$PR"
ask "The changed endpoints are listed, or the output says why there are none"

say "${STEPS[1]}"
go_on "run clusia tests $PR --write-loads (one agent turn on your account)"
clusia tests "$PR" --write-loads
clusia tests "$PR" --loads
ask "One item per changed endpoint, each with its mode and \"not run\""
read -r -p "  Type the id (slug) of the load test to run: " SLUG || SLUG=""
[ -n "$SLUG" ] || { fail "a load test id was given"; exit 1; }

say "${STEPS[2]}"
if status_has "" '"state":"\(running\|unhealthy\)"'; then
  echo "  Skipped: the system of $PR already runs."
else
  check "a load run with no system is refused" load_refused_with "" "Start the system first"
fi

say "${STEPS[3]}"
go_on "run clusia system start $PR (it prints the plan and asks before it sets up and starts)"
PR_STARTED=1
clusia system start "$PR"
check "this PR's system runs" status_has "" '"state":"running"'
go_on "run clusia system start $PR --main (it prepares main with its own approval, then starts main's system)"
MAIN_STARTED=1
clusia system start "$PR" --main
check "main's system runs" status_has "--main" '"state":"running"'

say "${STEPS[4]}"
check "main's containers are named -main and publish on 127.0.0.1 only" main_named_and_loopback

say "${STEPS[5]}"
go_on "run clusia tests $PR --run-load $SLUG (load on this PR's system only)"
clusia tests "$PR" --run-load "$SLUG"
code=$?
check "the single run exited 0" test "$code" = 0
ask "One round line printed, as round 1/1 · this PR · p95 … · … req/s · … errors"

say "${STEPS[6]}"
go_on "run clusia tests $PR --run-load $SLUG --on-main (alternated rounds on both systems)"
clusia tests "$PR" --run-load "$SLUG" --on-main
code=$?
echo "  clusia exited $code (0 done, 1 failed or worse than main, 124 timed out, 130 stopped)."
ask "The rounds alternated this PR, main, this PR, ... and the rows and a verdict printed"

say "${STEPS[7]}"
go_on "run the comparison again and press Ctrl-C during it"
trap 'true' INT
clusia tests "$PR" --run-load "$SLUG" --on-main
code=$?
trap 'exit 130' INT TERM HUP
check "the stopped comparison exited 130" test "$code" = 130
ask "It said the run was stopped and gave no verdict"

say "${STEPS[8]}"
go_on "run clusia system stop $PR --main"
clusia system stop "$PR" --main && MAIN_STARTED=0
check "a comparison without main's system is refused" load_refused_with "--on-main" "Start main's system first"

say "${STEPS[9]}"
go_on "run clusia system stop $PR"
clusia system stop "$PR" && PR_STARTED=0
check "no system container or network is left" no_system_object
if yes_or_no "Discard the review of $PR on this Mac now"; then
  check "the review is discarded" clusia review discard "$PR"
else
  echo "  Skipped: the review was kept."
fi

printf '\n%d passed, %d failed\n' "$passed" "$failed"
[ "$failed" = 0 ]
