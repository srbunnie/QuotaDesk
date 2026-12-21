# Connect Antigravity

On Windows, QuotaDesk reads model-group limits from the official Antigravity CLI using your existing sign-in.

## On Windows

1. Sign into the Antigravity CLI and check that `agy usage --json` returns quota data.
2. In QuotaDesk, add or enable the Antigravity subscription in **Settings › Connections**, then select **Refresh reading**.

Use **Next group / model** in the card menu to switch between available groups.

## When a reading is unavailable

The quota reader expects `agy.exe` in `%USERPROFILE%\.gemini\bin`. Check the CLI sign-in and command result, then use **Try again** in the card. The last valid reading appears as stale when refresh fails.
