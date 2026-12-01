# This controller owns only its query and watchdog, never the user's shell.
name=__HOST__
directory=$(mktemp -d) || exit 125
query=
watchdog=
cleanup() {
    if [ -n "$watchdog" ]; then kill "$watchdog" 2>/dev/null; wait "$watchdog" 2>/dev/null; fi
    if [ -n "$query" ]; then kill -KILL "$query" 2>/dev/null; wait "$query" 2>/dev/null; fi
    rm -f "$directory/result" "$directory/timeout"
    rmdir "$directory"
}
trap cleanup 0
trap 'exit 143' HUP TERM
trap 'exit 130' INT
case "$(uname -s)" in
    Linux) (ulimit -f 32; exec getent ahosts "$name") >"$directory/result" 2>/dev/null &;;
    Darwin) (ulimit -f 32; exec dscacheutil -q host -a name "$name") >"$directory/result" 2>/dev/null &;;
    *) exit 125;;
esac
query=$!
(
    timer=
    trap 'if [ -n "$timer" ]; then kill "$timer" 2>/dev/null; wait "$timer" 2>/dev/null; fi; exit 0' TERM HUP INT
    sleep 2 & timer=$!; wait "$timer"; timer=
    : >"$directory/timeout"
    kill -TERM "$query" 2>/dev/null
    sleep 1 & timer=$!; wait "$timer"; timer=
    kill -KILL "$query" 2>/dev/null
) >/dev/null 2>&1 &
watchdog=$!
wait "$query"; result=$?
query=
kill "$watchdog" 2>/dev/null; wait "$watchdog" 2>/dev/null; watchdog=
printf 'SODECK_RESOLVE_V1\n'
if [ -f "$directory/timeout" ]; then
    printf 'timeout\n'
elif [ "$result" -ne 0 ]; then
    printf 'notFound\n'
else
    # getent repeats each IP for stream/datagram/raw; dscacheutil labels addresses.
    addresses=$(awk '/^[[:space:]]*(ip_address|ipv6_address):/ { value=$2 }
        /^[0-9a-fA-F:.]+[[:space:]]/ { value=$1 }
        value != "" { if (!seen[value]++ && count++ < 8) print value; value="" }' "$directory/result")
    if [ -n "$addresses" ]; then printf 'ok\n%s\n' "$addresses"; else printf 'notFound\n'; fi
fi
printf 'END\n'
exit 0
