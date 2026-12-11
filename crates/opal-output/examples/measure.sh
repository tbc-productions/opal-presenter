#!/bin/sh
# Runs the two-outputs example for a fixed time and samples its CPU use and
# the GPU's utilisation once a second (macOS only: uses `ps` and `ioreg`, no
# sudo). The example's own frame-timing report is printed at the end.
#
# Usage: crates/opal-output/examples/measure.sh SECONDS [two-outputs options...]
# Build first: cargo build --release -p opal-output --example two-outputs
set -eu
secs=$1
shift
bin=${OPAL_OUTPUTS_BIN:-target/release/examples/two-outputs}
report=$(mktemp)
"$bin" --seconds "$secs" "$@" >"$report" 2>&1 &
pid=$!
sleep 3 # skip start-up
cpu_total=0 gpu_total=0 n=0
while kill -0 "$pid" 2>/dev/null; do
    cpu=$(ps -o %cpu= -p "$pid" 2>/dev/null | tr -d ' ') || break
    gpu=$(ioreg -r -d 1 -c IOAccelerator | sed -n 's/.*"Device Utilization %"=\([0-9]*\).*/\1/p' | head -1)
    [ -n "$cpu" ] || break
    cpu_total=$(echo "$cpu_total + $cpu" | bc)
    gpu_total=$((gpu_total + ${gpu:-0}))
    n=$((n + 1))
    sleep 1
done
wait "$pid" || true
cat "$report"
rm -f "$report"
if [ "$n" -gt 0 ]; then
    echo "process CPU: mean $(echo "scale=1; $cpu_total / $n" | bc)% of one core over $n samples"
    echo "GPU device utilisation: mean $((gpu_total / n))%"
fi
