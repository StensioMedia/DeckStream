#!/bin/bash
# Testar dispatch mot ersättningar i en privat katalog. Inga tjänster ändras.
set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd)
fixture=$(mktemp -d "${TMPDIR:-/tmp}/deck-run-test.XXXXXXXX")
trap 'rm -f -- "$fixture"/{deck-run,allowed,sudo,received,cpu-functions,cpu-snapshot}; rmdir -- "$fixture"' EXIT
# Kör den verkliga beräkningen med kontrollerade CPU-räknare.
sed -n '/^cpu_snapshot() {/,/^timer_json() {/p' "$script_dir/deck-run" | sed '$d' > "$fixture/cpu-functions"
# shellcheck source=/dev/null
source "$fixture/cpu-functions"
cpu_snapshot() {
    if [[ -e $fixture/cpu-snapshot ]]; then
        printf '%s\n' "2000 $snapshot_idle_after"
    else
        touch "$fixture/cpu-snapshot"
        printf '1000 900\n'
    fi
}
sleep() { [[ $1 == 5 ]]; }
# En 0,2-sekunderstopp under fem sekunder motsvarar 4 % belastning.
snapshot_idle_after=1860
[[ $(cpu_percent) == 4.0 ]]
rm -- "$fixture/cpu-snapshot"
snapshot_idle_after=900
[[ $(cpu_percent) == 100.0 ]]
rm -- "$fixture/cpu-snapshot"
printf 'Kort CPU-topp dämpad och ihållande full belastning verifierad.\n'
printf '%s\n' nginx techkoll.timer > "$fixture/allowed"
sed -e "s|^readonly allow_file=.*|readonly allow_file='$fixture/allowed'|" \
    -e "s|^readonly sudo=.*|readonly sudo='$fixture/sudo'|" \
    "$script_dir/deck-run" > "$fixture/deck-run"
cat > "$fixture/sudo" <<'STUB'
#!/bin/bash
set -eu
printf '%s\n' "$@" > "$RECEIVED"
STUB
chmod 0700 "$fixture/sudo"
export RECEIVED="$fixture/received"
for verb in restart reload; do
    SSH_ORIGINAL_COMMAND="$verb nginx" bash "$fixture/deck-run"
    diff -u <(printf '%s\n' -n /usr/bin/systemctl "$verb" nginx) "$RECEIVED"
done
SSH_ORIGINAL_COMMAND=reboot bash "$fixture/deck-run"
diff -u <(printf '%s\n' -n /usr/bin/systemctl reboot) "$RECEIVED"
rm -- "$RECEIVED"
for cmd in '' 'stop nginx' 'restart sshd' 'restart -a' 'restart  nginx' 'reboot now' 'metrics extra' 'reload nginx;' $'restart nginx\n'; do
    status=0
    SSH_ORIGINAL_COMMAND="$cmd" bash "$fixture/deck-run" 2>/dev/null || status=$?
    [[ $status == 2 && ! -e $RECEIVED ]] || { printf 'Avvisning misslyckades\n' >&2; exit 1; }
done
printf 'Tillåtna och avvisade deck-run-kommandon verifierade.\n'
