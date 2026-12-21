#!/usr/bin/env bash
# Grant macOS Accessibility and Screen Recording TCC permissions to test clients on a hosted CI
# runner. Hosted macOS runners allow sudo writes to the system TCC database (SIP protects only
# /System); a developer Mac uses System Settings instead.
#
# Usage: scripts/e2e/macos_tcc.sh <client-path> [more client paths...]
# Classifies: kTCCServiceAccessibility and kTCCServiceScreenCapture.
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "macos_tcc.sh: macOS only" >&2
  exit 77
fi
if [ "$#" -eq 0 ]; then
  echo "usage: $0 <client-path> [more client paths...]" >&2
  exit 64
fi

DB="/Library/Application Support/com.apple.TCC/TCC.db"
NOW="$(date +%s)"

for service in kTCCServiceAccessibility kTCCServiceScreenCapture; do
  for client in "$@"; do
    if [ ! -e "$client" ]; then
      echo "macos_tcc.sh: skipping missing client $client"
      continue
    fi
    # Resolve symlinks so TCC matches the real binary on disk.
    resolved="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$client")"
    sql_client="${resolved//\'/\'\'}"
    sql="INSERT OR REPLACE INTO access(service,client,client_type,auth_value,auth_reason,auth_version,csreq,policy_id,indirect_object_identifier_type,indirect_object_identifier,indirect_object_code_identity,flags,last_modified) \
VALUES('${service}','${sql_client}',1,2,4,1,NULL,NULL,0,'UNUSED',NULL,0,${NOW});"
    attempt=1
    until sudo sqlite3 -cmd ".timeout 10000" "$DB" "$sql"; do
      if [ "$attempt" -ge 4 ]; then
        echo "macos_tcc.sh: failed to grant $service to $resolved" >&2
        exit 1
      fi
      sleep $((attempt * 2))
      attempt=$((attempt + 1))
    done
    echo "granted $service to $resolved"
  done
done

sudo launchctl stop com.apple.tccd 2>/dev/null || true
sleep 2
