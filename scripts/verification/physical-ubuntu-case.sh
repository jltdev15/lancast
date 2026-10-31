#!/usr/bin/env bash
# Physical checks; real lock/suspend helpers require explicit environment opt-in.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${1:?desktop test executable}")"
case_name="${2:?revocation|paused-revocation|lock|suspend}"
case "$case_name" in revocation|paused-revocation|lock|suspend) ;; *) exit 2;; esac
out="$(realpath -m "${3:?fresh directory under .build/physical-ubuntu}")"
case "$out" in "$PWD/.build/physical-ubuntu/"*) ;; *) echo 'Refusing a non-test output path' >&2; exit 2;; esac
test ! -e "$out/$case_name.jsonl"
umask 077
mkdir -p "$out"
pids=()
cleanup() {
  if [ "${#pids[@]}" -gt 0 ]; then
    kill "${pids[@]}" 2>/dev/null || true
    wait "${pids[@]}" 2>/dev/null || true
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
python3 scripts/verification/physical-source.py > "$out/source.log" 2>&1 &
pids+=("$!")
stdbuf -oL dbus-monitor --session \
  "type='signal',interface='org.gnome.ScreenSaver',member='ActiveChanged'" \
  "type='signal',interface='org.freedesktop.portal.Session',member='Closed'" \
  "type='method_call',interface='org.freedesktop.portal.Session',member='Close'" \
  "type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.portal.Desktop'" \
  > "$out/session-signals.log" 2>&1 &
pids+=("$!")
stdbuf -oL dbus-monitor --system \
  "type='signal',sender='org.freedesktop.login1',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'" \
  > "$out/sleep-signals.log" 2>&1 &
pids+=("$!")
COMPUTERNAME=Ubuntu-Resilience-Fixture LANCAST_PHYSICAL_TEST=1 LANCAST_PHYSICAL_CASE="$case_name" LANCAST_PHYSICAL_OUTPUT="$out" \
  "$binary" --ignored --exact backend::ubuntu_tests::physical::portal_revocation_lock_and_suspend \
  --test-threads=1 --nocapture > "$out/test.log" 2>&1 &
test_pid=$!
pids+=("$test_pid")
if [ "$case_name" = lock ] && [ "${LANCAST_PHYSICAL_AUTO_LOCK:-}" = 1 ]; then
  python3 scripts/verification/physical-lock-action.py "$out" > "$out/lock-action.log" 2>&1 &
  pids+=("$!")
fi
if [ "$case_name" = suspend ] && [ "${LANCAST_PHYSICAL_AUTO_SUSPEND:-}" = 1 ]; then
  python3 scripts/verification/physical-suspend-action.py "$out" > "$out/suspend-action.log" 2>&1 &
  pids+=("$!")
fi
printf 'Physical Ubuntu case %s. Evidence: %s\n' "$case_name" "$out"
while kill -0 "$test_pid" 2>/dev/null; do
  printf 'Physical test alive %s\n' "$(date -u +%H:%M:%S)"
  sleep 10
done
wait "$test_pid"
