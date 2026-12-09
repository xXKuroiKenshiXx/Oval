#!/bin/sh
# Checks an installed Oval X: it starts, draws a window, and downloads a file
# from a local web server through the real engine.
#   smoke.sh [command that runs oval]      (needs ffmpeg, python3, xvfb-run)
set -eu
run=${1:-oval}
work=$(mktemp -d)
export OVAL_CONFIG_DIR="$work/config"
mkdir -p "$OVAL_CONFIG_DIR" "$work/www" "$work/out"
$run --version
ffmpeg -loglevel error -f lavfi -i testsrc=size=320x240:rate=15 -f lavfi -i sine -t 2 -pix_fmt yuv420p -shortest "$work/www/sample.mp4"
python3 -m http.server 8765 --bind 127.0.0.1 --directory "$work/www" > /dev/null 2>&1 &
server=$!
sleep 2
$run --selftest --folder "$work/out" http://127.0.0.1:8765/sample.mp4
test -n "$(find "$work/out" -type f -name '*.mp4' -size +1k)"
kill $server
# the window stays open until the timeout ends it
code=0
export LIBGL_ALWAYS_SOFTWARE=1
if command -v xvfb-run > /dev/null; then
  xvfb-run -a timeout 25 $run || code=$?
else
  Xvfb :99 > /dev/null 2>&1 &
  sleep 3
  DISPLAY=:99 timeout 25 $run || code=$?
fi
test "$code" = 124
echo "SMOKE ok"
