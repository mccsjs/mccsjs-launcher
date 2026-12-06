#!/bin/bash
export PATH="$PATH:/c/Users/mccsjs/.workbuddy/binaries/node/versions/22.23.4-6/node_modules/bun/bin"
cd /e/LAUNCHER
LOG="$APPDATA/com.megalithofficial.basalt-launcher/logs/basalt.2026-12-06.log"
taskkill //F //IM basalt-launcher.exe > /dev/null 2>&1
taskkill //F //IM tauri.exe > /dev/null 2>&1
taskkill //F //IM vite.exe > /dev/null 2>&1
sleep 2
for i in 1 2 3 4 5 6 7 8; do
  echo "===== DEV $i $(date +%H:%M:%S) ====="
  BEFORE=$(wc -l < "$LOG")
  bun run dev > /tmp/dev_cycle_$i.log 2>&1 &
  BPID=$!
  STARTED=""
  for t in $(seq 1 40); do
    sleep 1
    if tasklist //FI "IMAGENAME eq basalt-launcher.exe" 2>/dev/null | grep -qi basalt; then STARTED=yes; break; fi
  done
  if [ -z "$STARTED" ]; then echo "APP DID NOT START"; tail -3 /tmp/dev_cycle_$i.log; fi
  sleep 8
  AFTER=$(wc -l < "$LOG")
  echo "new_log_lines=$((AFTER-BEFORE))"
  powershell -NoProfile -ExecutionPolicy Bypass -File "C:\Users\mccsjs\AppData\Local\Temp\printwin.ps1" -Out "C:\Users\mccsjs\AppData\Local\Temp\pw_$i.png" | grep PRINTWIN
  taskkill //F //IM basalt-launcher.exe > /dev/null 2>&1
  sleep 2
  kill $BPID 2>/dev/null
  taskkill //F //IM tauri.exe > /dev/null 2>&1
  taskkill //F //IM vite.exe > /dev/null 2>&1
  taskkill //F //IM bun.exe > /dev/null 2>&1
  sleep 2
done
echo ALL DONE
