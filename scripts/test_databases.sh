#!/usr/bin/env bash
# Run the tests of databases against a real PostgreSQL
# (crates/sarfarc/tests/databases_real.rs), those of the billing service
# (crates/sarfar/tests/billing.rs), and every command of docs/service.md
# (scripts/check_service.py): start a server of their own, with
# a standby, in a new directory under /tmp, run them, and stop it and remove
# the directory, however they end.
#
#   scripts/test_databases.sh                 the tests, with the programs on PATH
#   PG_BIN=/usr/lib/postgresql/16/bin scripts/test_databases.sh
#   scripts/test_databases.sh -- standby      more arguments go to cargo test,
#                                             and nothing else is run
#   scripts/test_databases.sh --service       the billing service alone
#
# PostgreSQL does not run as root: run by root, this starts the server as the
# user `postgres`, or as $PG_USER.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -z "${PG_BIN:-}" ]; then
    if command -v initdb >/dev/null; then
        PG_BIN=$(dirname "$(command -v initdb)")
    else
        PG_BIN=$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -1)
    fi
fi
if [ ! -x "${PG_BIN:-}/initdb" ]; then
    echo "test_databases.sh: no initdb found: install PostgreSQL's server, or name its programs with PG_BIN" >&2
    exit 1
fi

DIR=$(mktemp -d /tmp/sarfar-pg.XXXXXX)
# A port nobody listens on, and the next one for the standby.
PORT=$(python3 - <<'PY'
import random, socket
while True:
    port = random.randrange(20000, 60000)
    try:
        for each in (port, port + 1):
            with socket.socket() as s:
                s.bind(("127.0.0.1", each))
        break
    except OSError:
        pass
print(port)
PY
)

server() {
    if [ "$(id -u)" -eq 0 ]; then
        su -s /bin/sh "${PG_USER:-postgres}" -c "cd '$DIR' && $1"
    else
        sh -c "cd '$DIR' && $1"
    fi
}

finish() {
    for data in standby main; do
        if [ -f "$DIR/$data/postmaster.pid" ]; then
            server "'$PG_BIN/pg_ctl' -D '$DIR/$data' -m immediate -s stop" || true
        fi
    done
    rm -rf "$DIR"
}
trap finish EXIT
trap 'exit 130' INT TERM

if [ "$(id -u)" -eq 0 ]; then
    chown "${PG_USER:-postgres}" "$DIR"
fi
server "'$PG_BIN/initdb' -D main -U postgres --auth=trust -E UTF8 --locale=C >/dev/null"
# How each user of the tests is asked who it is.
cat >"$DIR/main/pg_hba.conf" <<'HBA'
local all,replication all trust
host all by_md5 127.0.0.1/32 md5
host all by_plain 127.0.0.1/32 password
host all by_trust 127.0.0.1/32 trust
host all all 127.0.0.1/32 scram-sha-256
HBA
start() {
    server "'$PG_BIN/pg_ctl' -D '$1' -l '$1.log' -s -w -o \"-p $2 -k '$DIR' -c listen_addresses=127.0.0.1 -c fsync=off\" start" || {
        cat "$DIR/$1.log" >&2
        exit 1
    }
}
start main "$PORT"
server "'$PG_BIN/pg_basebackup' -h '$DIR' -p $PORT -U postgres -D standby -X stream -c fast"
server "touch standby/standby.signal"
start standby "$((PORT + 1))"

"$PG_BIN/postgres" --version >&2
export SARFAR_TEST_POSTGRES="$DIR:$PORT"
if [ "${1:-}" != --service ]; then
    cargo test -p sarfarc --test databases_real --locked "$@"
    # Some of its tests and no more, where any were named.
    if [ "$#" -gt 0 ]; then
        exit 0
    fi
    # And from inside the sandbox of the command line.
    cargo test -p sarfar --test sandbox --locked a_real_database
fi
cargo test -p sarfar --test billing --locked
export PATH="$PG_BIN:$PATH"
python3 scripts/check_service.py "${CARGO_TARGET_DIR:-target}/debug/sarfar" "$SARFAR_TEST_POSTGRES"
