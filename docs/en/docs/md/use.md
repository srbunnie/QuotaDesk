# Use the panel

How to read the cards, the office, the edge bar, the mini monitor and the alerts, and what each click does.

![Panel with the Codex 5-hour limit used up, Claude at 93% and 2 pending permission requests (simulated data)](https://srbunnie.github.io/QuotaDesk/assets/screens/panel-waiting.png)

## The office

Each AI has a room and a character that shows its state at a glance:

| The character… | Means |
|---|---|
| types | the AI is working |
| thinks | the AI is waiting for you (permission or question) |
| drinks coffee | the AI is idle |
| looks for a phone signal | there's no reading from the tool |

You can switch between the **Office** (default), **Retro** and **Cards only** looks in **Settings › Appearance**:

![Classic Retro look with three desks and large numeric cards (simulated data)](https://srbunnie.github.io/QuotaDesk/assets/screens/panel-retro.png)

With **Real weather in the window** turned on in **Settings › Connections**, the office windows display your city's live sky (sunrise, sunshine, clouds, rain, storm, snow and moon phase) via **Open-Meteo** with **MET Norway** fallback.

## The cards

Each card shows configured windows (such as **5 HOURS** and **WEEKLY**, credit balance/spend for Magnific & OpenRouter, or 30-day Anthropic API spend), your spending pace and reset countdown.

- **Pace marker:** the vertical tick on each bar shows where usage would sit if you spent evenly until reset.
- **`↻ N` (reset credits):** when the account reports extra reset credits available (such as Codex), a green badge next to the status shows how many remain and when they expire.
- **`~`** marks estimated values, such as Claude's local desktop app history when no recent statusLine reading exists.
- **Stale reading:** when a source doesn't answer, the card preserves the last reading instead of inventing a number.
- **Pending bell badge:** at the top of the panel, a counter on the bell icon tells you how many Claude Code sessions are waiting for permission or input.

### The card menu

The **`⋯`** button in the corner of each card holds actions for that tool:

- **Refresh usage:** reads the tool again now.
- **Connect / Manage connections** or **How to connect…** (opens that tool's guide in these docs).
- **See pending:** lists sessions waiting for you.
- **Next group / model** (Antigravity) and quick switching for creative tools (Magnific).
- **Detail level:** icon only, icon + status or full data.
- **Visible windows:** choose which windows stay shown on the card without disabling background alerts.
- **Hide tool:** removes the card from the panel (can be re-enabled anytime in **Settings › Connections**).

## Alerts

- **Waiting for you:** when a Claude Code session asks for permission or asks a question, Windows shows a system notification and the bell counter lights up.
- **Quota reset:** notifies when a depleted quota window resets (**Settings › Alerts**).
- **Sound:** plays a soft chime when an agent requests attention (**Sound on attention**).

## The edge bar

![Minimal edge bar with dual rings and Claude Code forecast bubble (simulated data)](https://srbunnie.github.io/QuotaDesk/assets/screens/notch.png)

The edge bar docks to any edge of any monitor in two styles (**Settings › Appearance › Edge bar style**):

- **Minimal (notch style):** collapsed into a slim strip along the monitor edge; hovering opens dual rings instantly (zero animation delay) per tool — 5-hour outer ring, weekly inner ring — plus a forecast card with usage, pace, headroom and depletion time. Click the bubble to toggle between *Resets in* and *Runs out in*.
- **Expanded:** a compact list with horizontal/vertical bars.
- **Right-click menu:** pin/keep the bar open, open the main panel, switch styles, center on the edge or turn off. Drag to snap it to another monitor edge.

## The tray icon

The tray icon near the clock shows colored gauges per tool and a right-click menu to open or minimize the panel, refresh now (`F5`), toggle the edge bar or mini monitor, and open these docs.

## Mini monitor (3.5" Turing screen) & Simulator

![Turing 3.5-inch Simulator displaying a 480x320 layout with zoom and paging controls (simulated data)](https://srbunnie.github.io/QuotaDesk/assets/screens/turing-sim.png)

Plug in a 3.5" USB-C screen (Turing Smart Screen and compatible CH340 clones) as a permanent side display:

1. Close the screen manufacturer's software first (only one app can hold the serial port).
2. Open **Settings › Monitors** and turn on **Second screen (mini monitor)** — plus **USB screen on its side** if mounted landscape (`480×320` rotated 90°).
3. Choose **Providers per screen** (`1`, `2` or `3`), hide characters or header, scale fonts for distance reading and select which providers appear on it.
4. Click **Simulate screen on desktop › Open preview** to inspect and tune your layout live at `1×`, `1.5×` or `2×` zoom before sending to hardware.

## Shortcuts

| Key | What it does |
|---|---|
| `F5` | Refreshes every tool right away (with a progress ring on the refresh button) |
| `F11` | Switches between **Desktop** and **Compact** resolution |
| `Esc` | Closes open menus and modal dialogs |
