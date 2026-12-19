#!/usr/bin/env bash
# Machine-wide serialize wrapper for scripts/verify (see docs/tooling.md).
set -eu -o pipefail

LOCK_DIR=/tmp/superreader-verify.lock
PRESCRIBED_LOAD=8
LOCK_DIR_MIN_AGE_SEC=60
VERIFY_CHILD_PID=

# A caller may lower the ceiling. A value above 8, including 999, stays 8.
prescribed_ceiling() {
  local requested="${1:-$PRESCRIBED_LOAD}"
  awk -v r="$requested" -v p="$PRESCRIBED_LOAD" 'BEGIN {
    r += 0
    p += 0
    if (r <= 0) r = p
    print (r < p ? r : p)
  }'
}

MAX_LOAD="$(prescribed_ceiling "${SR_VERIFY_MAX_LOAD:-$PRESCRIBED_LOAD}")"

pause() {
  local i
  for ((i = 0; i < $1; i++)); do
    read -r -t 1 _ <&3 || :
  done
}

close_pause_fifo() {
  exec 3>&- 2>/dev/null || true
}

one_min_load() {
  if sysctl -n vm.loadavg &>/dev/null; then
    sysctl -n vm.loadavg | tr -d '{}' | awk '{print $1}'
  else
    awk '{print $1}' /proc/loadavg
  fi
}

lock_dir_age_sec() {
  local now mtime
  if stat -c %Y "$LOCK_DIR" &>/dev/null; then
    mtime=$(stat -c %Y "$LOCK_DIR")
    now=$(date +%s)
  else
    mtime=$(stat -f %m "$LOCK_DIR")
    now=$(date +%s)
  fi
  echo $((now - mtime))
}

lock_holder() {
  local pid branch started
  pid=$(cat "$LOCK_DIR/pid" 2>/dev/null || echo '?')
  branch=$(cat "$LOCK_DIR/branch" 2>/dev/null || echo '?')
  started=$(cat "$LOCK_DIR/started" 2>/dev/null || echo '?')
  echo "pid ${pid} branch ${branch} since ${started}"
}

clear_stale_lock() {
  [[ -d "$LOCK_DIR" ]] || return 1

  if [[ ! -f "$LOCK_DIR/pid" ]]; then
    if [[ "$(lock_dir_age_sec)" -lt "$LOCK_DIR_MIN_AGE_SEC" ]]; then
      return 1
    fi
    echo "clearing verify lock without pid metadata (older than ${LOCK_DIR_MIN_AGE_SEC}s)"
    rm -rf "$LOCK_DIR"
    return 0
  fi

  local holder
  holder=$(cat "$LOCK_DIR/pid")
  if kill -0 "$holder" 2>/dev/null; then
    return 1
  fi
  echo "clearing stale verify lock (pid ${holder})"
  rm -rf "$LOCK_DIR"
  return 0
}

release_lock() {
  [[ -d "$LOCK_DIR" ]] || return 0
  [[ -f "$LOCK_DIR/pid" ]] || return 0
  [[ "$(cat "$LOCK_DIR/pid")" == "$$" ]] || return 0
  rm -f "$LOCK_DIR/pid" "$LOCK_DIR/branch" "$LOCK_DIR/started"
  rmdir "$LOCK_DIR"
  echo "verify lock released with rmdir"
}

on_shell_exit() {
  close_pause_fifo
  release_lock
}

on_signal() {
  local sig=$1 code=$2 child
  trap - EXIT INT TERM
  child=$VERIFY_CHILD_PID
  if [[ -n "$child" ]] && kill -0 "$child" 2>/dev/null; then
    kill -s "$sig" "$child" 2>/dev/null || true
    set +e
    wait "$child" 2>/dev/null
    set -e
  fi
  close_pause_fifo
  release_lock
  exit "$code"
}

acquire_lock() {
  clear_stale_lock || true
  if mkdir "$LOCK_DIR" 2>/dev/null; then
    local branch
    branch=$(git branch --show-current 2>/dev/null || echo unknown)
    printf '%s\n' "$$" >"$LOCK_DIR/pid"
    printf '%s\n' "$branch" >"$LOCK_DIR/branch"
    date -u +%Y-%m-%dT%H:%M:%SZ >"$LOCK_DIR/started"
    echo "verify lock acquired: $LOCK_DIR"
    return 0
  fi
  echo "not started: verify lock is held by $(lock_holder). No process was killed."
  exit 75
}

refuse_running_shell() {
  local listed
  listed=$(pgrep -fl '/spike-shell$' || true)
  if [[ -n "$listed" ]]; then
    echo "not started: spike-shell is already running. No process was killed."
    printf '%s\n' "$listed"
    return 75
  fi
  return 0
}

if [[ "${SR_VERIFY_LOCK_SELF_TEST:-}" == "1" ]]; then
  case "${SR_VERIFY_LOCK_TEST_CASE:-load}" in
    load)
      load="${SR_VERIFY_LOCK_TEST_LOAD:-0}"
      echo "load ${load} (no idle ceiling)"
      echo "admit"
      exit 0
      ;;
    held)
      parent=$(mktemp -d "${TMPDIR:-/tmp}/harness-lock.XXXXXX")
      set +e
      (
        LOCK_DIR="$parent/lock"
        if [[ "$LOCK_DIR" == /tmp/superreader-verify.lock ]]; then
          echo "self-test will not touch the shared lock" >&2
          exit 1
        fi
        mkdir "$LOCK_DIR"
        printf '%s\n' "$$" >"$LOCK_DIR/pid"
        printf 'harness-self-test\n' >"$LOCK_DIR/branch"
        date -u +%Y-%m-%dT%H:%M:%SZ >"$LOCK_DIR/started"
        acquire_lock
      )
      status=$?
      set -e
      rm -rf "$parent"
      exit "$status"
      ;;
    shell)
      parent=$(mktemp -d "${TMPDIR:-/tmp}/harness-pgrep.XXXXXX")
      cat >"$parent/pgrep" <<'EOF'
#!/bin/sh
echo "4242 /tmp/harness-not-a-process/spike-shell"
exit 0
EOF
      chmod +x "$parent/pgrep"
      set +e
      (
        PATH="$parent:$PATH"
        hash -r
        refuse_running_shell
      )
      status=$?
      set -e
      rm -rf "$parent"
      exit "$status"
      ;;
    *)
      echo "unknown lock self-test ${SR_VERIFY_LOCK_TEST_CASE}" >&2
      exit 1
      ;;
  esac
fi

trap on_shell_exit EXIT
trap 'on_signal INT 130' INT
trap 'on_signal TERM 143' TERM

acquire_lock
if ! refuse_running_shell; then
  release_lock
  exit 75
fi

load=$(one_min_load)
echo "verify starting: 1m loadavg=${load}"
export SR_VERIFY_LOCK_HELD=1
if [[ -z "${SR_VERIFY_LOAD_START:-}" ]]; then
  export SR_VERIFY_LOAD_START="$load"
fi

status=0
if [[ "${SR_VERIFY_STUB:-}" == "1" ]]; then
  _verify_pause_fifo=$(mktemp -u "${LOCK_DIR}.pause.XXXXXX")
  mkfifo "$_verify_pause_fifo"
  exec 3<>"$_verify_pause_fifo"
  rm -f "$_verify_pause_fifo"
  (
    echo "verify stub: scripts/verify $*"
    echo "verify stub start $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    pause "${SR_VERIFY_STUB_SLEEP:-2}"
    echo "verify stub end $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    exit "${SR_VERIFY_STUB_EXIT:-0}"
  ) &
  VERIFY_CHILD_PID=$!
  wait "$VERIFY_CHILD_PID" || status=$?
else
  scripts/verify "$@" &
  VERIFY_CHILD_PID=$!
  wait "$VERIFY_CHILD_PID" || status=$?
fi

exit "$status"
