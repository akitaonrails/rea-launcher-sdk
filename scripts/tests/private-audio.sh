#!/bin/sh
# Tests scripts/private-audio.sh with stand-in PipeWire programs and pactl:
#   sh scripts/tests/private-audio.sh
# Nothing here reaches a real sound server: PATH holds only the stand-ins and
# the system tools they need.
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
ROOT=$(cd "$HERE/../.." && pwd -P)
T=$(mktemp -d "${TMPDIR:-/tmp}/rea-private-audio-test.XXXXXX")
trap 'rm -rf "$T"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

B=$T/bin
mkdir -p "$B"
# setsid and the three servers: pipewire-pulse makes its socket like the real one.
printf '#!/bin/sh\n"$@" &\n' > "$B/setsid"  # the real one forks when it leads a process group
printf '#!/bin/sh\necho $$ >> "$PA_LOG.pids"\nexec sleep 30\n' > "$B/pipewire"
printf '#!/bin/sh\necho "XDG_CONFIG_HOME=$XDG_CONFIG_HOME" > "$XDG_RUNTIME_DIR/wp.env"\necho $$ >> "$PA_LOG.pids"\nexec sleep 30\n' > "$B/wireplumber"
cat > "$B/pipewire-pulse" <<'EOF'
#!/bin/sh
mkdir -p "$XDG_RUNTIME_DIR/pulse"
echo $$ >> "$PA_LOG.pids"
exec python3 -I -c 'import socket,sys,time
s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(1); time.sleep(30)' "$XDG_RUNTIME_DIR/pulse/native"
EOF
# pactl: logs every call (with PULSE_SERVER as it saw it); `info` reports the
# --server it was given, or FAKE_SERVER (a server that is not ours).
cat > "$B/pactl" <<'EOF'
#!/bin/sh
echo "PULSE_SERVER=${PULSE_SERVER:-} $*" >> "$PA_LOG"
srv=''
[ "${1:-}" = --server ] && srv=$2
case " $* " in *" info "*) echo "Server String: ${FAKE_SERVER:-$srv}" ;; esac
exit 0
EOF
chmod +x "$B"/*
for t in sh env sleep mktemp chmod mkdir cat rm grep kill python3 dirname; do
  p=$(command -v "$t") && ln -sf "$p" "$B/$t" 2>/dev/null
done

run() { # [FAKE_SERVER] -> rc in $rc, log in $T/pactl.log
  : > "$T/pactl.log"; : > "$T/pactl.log.pids"
  env -i PATH="$B" PA_LOG="$T/pactl.log" REA_PA_TMP="$T" PULSE_SERVER=unix:/run/user/1000/pulse/native \
    ${1:+FAKE_SERVER=$1} sh -c '. "$1"; echo "rt=$REA_PA_RT"; grep -h . "$REA_PA_RT"/cfg/wireplumber/wireplumber.conf.d/*.conf; cat "$REA_PA_RT/wp.env"; privaudio_stop; if [ -d "$REA_PA_RT" ]; then echo left; fi' sh "$ROOT/scripts/private-audio.sh" > "$T/out" 2>&1
  rc=$?
  alive=''
  for x in $(cat "$T/pactl.log.pids"); do kill -0 "$x" 2>/dev/null && { alive="$alive $x"; kill "$x"; }; done
}

run
[ "$rc" = 0 ] && ok "a private server starts" || bad "a private server starts (rc $rc): $(cat "$T/out")"
grep -q '/run/user/' "$T/pactl.log" && bad "no pactl call reaches the inherited server: $(cat "$T/pactl.log")" || ok "no pactl call reaches the inherited server"
n=$(grep -c . "$T/pactl.log"); m=$(grep -c -- "--server unix:$T/rea-pa\." "$T/pactl.log")
[ "$n" -gt 0 ] && [ "$n" = "$m" ] && ok "every pactl call names the private socket" || bad "every pactl call names the private socket: $(cat "$T/pactl.log")"
grep -q 'set-default-sink rea_null' "$T/pactl.log" && ok "the null sink is the private default" || bad "the null sink is the private default"
grep -q 'monitor.alsa = disabled' "$T/out" && grep -q 'monitor.bluez = disabled' "$T/out" && ok "wireplumber watches no sound card" || bad "wireplumber watches no sound card: $(cat "$T/out")"
grep -q "XDG_CONFIG_HOME=$T/rea-pa\." "$T/out" && ok "wireplumber reads the private config" || bad "wireplumber reads the private config"
grep -q '^left' "$T/out" && bad "privaudio_stop removes its folder" || ok "privaudio_stop removes its folder"
[ "$(grep -c . "$T/pactl.log.pids")" = 3 ] && [ -z "$alive" ] && ok "privaudio_stop ends the three servers it started" || bad "privaudio_stop ends the three servers it started (still running:$alive)"

run /run/user/1000/pulse/native
[ "$rc" != 0 ] && ok "a server that isn't the private one is refused" || bad "a server that isn't the private one is refused"
grep -qE 'load-module|set-default-sink' "$T/pactl.log" && bad "nothing is changed on a refused server: $(cat "$T/pactl.log")" || ok "nothing is changed on a refused server"
ls "$T" | grep -q '^rea-pa\.' && bad "a refused run removes its folder" || ok "a refused run removes its folder"
[ -z "$alive" ] && ok "a refused run ends its servers" || bad "a refused run ends its servers (still running:$alive)"

[ "$fails" = 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }
