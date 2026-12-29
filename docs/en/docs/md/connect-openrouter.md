# Connect OpenRouter

Sign in once in your browser and the card shows your balance, daily spending and forecast.

**Shows:** your US$ balance (or key limit/usage), daily spend and exhaustion forecast.

## Step by step

1. Open **Settings › Accounts** (`Contas`). If OpenRouter is not on the list, click **+ Add account** (`+ Adicionar conta`). Then click **Connect** (`Conectar`).
2. Sign in to OpenRouter in your browser and authorize.
3. Return to QuotaDesk.

## Where the data comes from

OpenRouter's official MCP (`mcp.openrouter.ai/mcp`). The OAuth token is stored in `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, protected with **Windows DPAPI** so only your Windows user on this machine can read it.

## Switch accounts

In **Settings › Accounts**, click **More options** (`Mais opções`) on the account row and choose **Switch account** (`Trocar conta`). The current login is forgotten and the browser opens again.

## Troubleshooting

| Message | What to do |
|---|---|
| *Login vencido* (login expired) | The login is past 7 days or was revoked. Click **Reconnect** (`Reconectar`). |
| *Não foi possível falar com o OpenRouter* (no answer) | Network or service error. QuotaDesk retries on its own and keeps the last reading, marked as stale. |

## The login lasts 7 days

OpenRouter does not renew this login on its own: after one week, the account shows *Login vencido* (login expired). Click **Reconnect** (`Reconectar`) in **Settings › Accounts**. The key it creates has a US$ 0 limit on purpose: it can only read the balance, never spend.

## Organization accounts and personal keys

If your organization restricts access to the credit balance, the card shows the reading as unavailable. Check your workspace permissions in OpenRouter.

## Disconnect

In **Settings › Accounts**, click **More options** (`Mais opções`) on the account row and choose **Remove account** (`Remover conta`). To revoke access on the service side as well, remove the authorization on the OpenRouter site.
