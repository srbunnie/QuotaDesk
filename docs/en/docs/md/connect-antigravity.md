# Connect Antigravity

On Windows, QuotaDesk reads model-group limits from the official Antigravity CLI using your existing sign-in.

## On Windows

1. Sign into the Antigravity CLI and check that `agy usage --json` returns quota data.
2. In QuotaDesk, open **Settings › Accounts** (`Contas`). If Antigravity is not on the list, click **+ Add account** (`+ Adicionar conta`). Then click **Check now** (`Verificar agora`).

Use **Next group / model** (`Próximo grupo / modelo`) in the card menu to switch between available groups.

## When a reading is unavailable

QuotaDesk looks for `agy.exe` in `%LOCALAPPDATA%\agy\bin`, the official installer's folder, and then in `%USERPROFILE%\.gemini\bin`, from older versions. Check the CLI sign-in and command result, then use **Try again** in the card. The last valid reading appears as stale when refresh fails.
