#!/bin/sh
# QuotaDesk (Tauri) statusLine for Claude Code on macOS. Claude Code pipes a JSON on stdin after each reply; this
# keeps only the account's rate limits (5-hour and 7-day: used percentage and reset time) in the QuotaDesk profile
# folder. Nothing is sent anywhere and no credential is read. Prints a short line for Claude Code's status bar.
# JSON is read with /usr/bin/plutil, which ships with macOS, so neither jq nor python is needed.

input=$(cat)

extract() {
    printf '%s' "$input" | /usr/bin/plutil -extract "$1" "$2" -o - - 2>/dev/null
}

five_hour=$(extract rate_limits.five_hour json)
seven_day=$(extract rate_limits.seven_day json)

if [ -n "$five_hour" ] || [ -n "$seven_day" ]; then
    data_dir="${QUOTADESK_TAURI_DATA_DIR:-$HOME/Library/Application Support/com.quotadesk.opensource.dev}"
    if mkdir -p "$data_dir" 2>/dev/null; then
        temporary=$(mktemp "$data_dir/claude-limits.XXXXXX" 2>/dev/null)
        if [ -n "$temporary" ]; then
            captured_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)
            # Write then rename, so QuotaDesk never reads a half-written file.
            if printf '{"captured_at":"%s","rate_limits":{"five_hour":%s,"seven_day":%s}}' \
                "$captured_at" "${five_hour:-null}" "${seven_day:-null}" >"$temporary"; then
                mv -f "$temporary" "$data_dir/claude-limits.json" 2>/dev/null
            fi
            # A failed rename must not leave temporary files piling up in the profile folder.
            rm -f "$temporary" 2>/dev/null
        fi
    fi
fi

used=$(extract rate_limits.five_hour.used_percentage raw)
case "$used" in
    '' | *[!0-9.]*) echo 'Claude | QuotaDesk' ;;
    *)
        remaining=$(awk -v used="$used" 'BEGIN { left = 100 - used; if (left < 0) left = 0; printf "%d", left + 0.5 }')
        echo "Claude 5h: ${remaining}% restante"
        ;;
esac
