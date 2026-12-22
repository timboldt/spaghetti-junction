#!/bin/sh
# Builds the web page as one file, target/web/index.html, that opens straight from disk.
set -e
cd "$(dirname "$0")/../.."
cargo build --release -p web --target wasm32-unknown-unknown
mkdir -p target/web
python3 - <<'PY'
import base64
wasm = base64.b64encode(open("target/wasm32-unknown-unknown/release/web.wasm", "rb").read()).decode()
page = open("crates/web/page.html").read()
assert page.count("@WASM@") == 1
open("target/web/index.html", "w").write(page.replace("@WASM@", wasm))
PY
echo "target/web/index.html"
