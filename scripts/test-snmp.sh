#!/bin/sh
# Runs the live SNMP tests against a disposable snmpd on loopback (net-snmp, included with macOS).
set -eu
cd "$(dirname "$0")/.."
snmpd=$(command -v snmpd || echo /usr/sbin/snmpd)
dir=$(mktemp -d)
mkdir "$dir/state"
cat > "$dir/agent.conf" <<'CONF'
rocommunity bakutest 127.0.0.1
createUser bakusha SHA "auth-pass-1" AES "priv-pass-1"
rouser bakusha priv
CONF
SNMP_PERSISTENT_DIR="$dir/state" SNMPCONFPATH="$dir" "$snmpd" -f -C -c "$dir/agent.conf" -Lf "$dir/log" udp:127.0.0.1:1161 &
agent=$!
trap 'kill $agent 2>/dev/null; rm -rf "$dir"' EXIT
sleep 1
BAKUNET_TEST_SNMP=127.0.0.1:1161 cargo test -p bakunet live_agent -- --ignored --nocapture
