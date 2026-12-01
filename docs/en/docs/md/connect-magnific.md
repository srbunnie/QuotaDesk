# Connect Magnific

Sign in once in your browser and the Creative card shows your credit balance.

**Shows:** your credit balance, daily spending pace and when the balance runs out at that pace. Appears on the **Creative** card.

## Step by step

1. Open **Settings › Connections › + Add** (or click **Connect…** from the card menu `⋯` or tray menu).
2. Your browser opens Magnific's official login. Sign in and authorize access.
3. Return to QuotaDesk. Your balance loads within seconds.

## Where the data comes from

Magnific's official MCP (`mcp.magnific.com`), using only balance-reading tools. The OAuth token is saved in `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, encrypted with **Windows DPAPI** so only your Windows user on this machine can decrypt it.

## Switch accounts

Card menu (`⋯`) › **Switch account…** or **Settings › Connections › Manage**. It clears the current login and reopens OAuth in your browser. If the browser automatically signs into the same account, sign out on the Magnific site first.

## Troubleshooting

| Message | What to do |
|---|---|
| *Connect or re-authorize Magnific…* | Login expired or revoked. Reconnect under **Connections** or from the card menu. |
| *Could not read the Magnific credits…* | Network or upstream outage. The card preserves the last reading marked as stale. |

## Disconnect

Open **Settings › Connections › Manage** and click **Remove** on the Magnific connection (deletes the local DPAPI credential). To revoke access remotely as well, remove authorization in your Magnific account settings.
