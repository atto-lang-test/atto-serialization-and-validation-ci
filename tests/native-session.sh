#!/bin/sh
# Build with ATTO_LLVM_ROOT=/trusted/llvm cargo build --locked --features native-session-v1
set -eu
driver=${ATTO_C_DRIVER:-target/debug/attoc-c}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
hash=$(printf '%064d' 0)
src=$tmp/test.atto
cat > "$src" <<'ATTO'
import store from "native:archive_store";
pub fnc main(Bytes payload): int {
  const db = store.open_blocking();
  defer db.close();
  const stmt = db.prepare_verify_blocking();
  defer stmt.close();
  const int row = db.append_blocking(payload);
  return stmt.verify_blocking(row, payload);
}
ATTO
emit() { "$driver" --native-session-v1 "$1" archive_store session_blocking "$hash" "$src"; }
reject() {
    status=0
    emit "$1" > "$tmp/rejected" 2>/dev/null || status=$?
    test "$status" = 1
    test ! -s "$tmp/rejected"
}
emit regular > "$tmp/main.c"
grep -q '"p00a00s01r02"' "$tmp/main.c"
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror -pedantic -c "$tmp/main.c" -o "$tmp/main.o"
reject tenant
ln -s "$src" "$tmp/link.atto"
if "$driver" --native-session-v1 regular archive_store session_blocking "$hash" "$tmp/link.atto" > "$tmp/link-out" 2>/dev/null; then exit 1; fi
test ! -s "$tmp/link-out"
if "$driver" --native-session-v1 tenant archive_store session_blocking "$hash" "$src" -o "$tmp/out" > "$tmp/tenant-out" 2>/dev/null; then exit 1; fi
test ! -e "$tmp/out"
test ! -s "$tmp/tenant-out"
sed -i 's/defer stmt.close()/stmt.close()/' "$src"
reject regular
truncate -s 262145 "$src"
reject regular
