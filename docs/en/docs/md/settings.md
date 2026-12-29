# Settings

What each option in the seven tabs does: **Accounts**, **Cards**, **Appearance**, **Window**, **USB screen**, **Alerts** and **About**.

Open them via the gear button at the top of the panel or the tray menu. The app is in Portuguese, so this page gives the name on screen next to each option.

![Settings window on the Accounts tab, with the state and the main action of each account (Portuguese UI, simulated data)](https://srbunnie.github.io/QuotaDesk/assets/screens/settings.png)

## Accounts (`Contas`)

Each row shows the account, the state of its reading and one main action:

| Action | When it shows |
|---|---|
| **Check now** (`Verificar agora`) | The account is on. Reads again and updates the card. |
| **Connect** or **Reconnect** (`Conectar`, `Reconectar`) | OpenRouter needs you to sign in in the browser. |
| **Turn on** (`Ativar`) | The account is off. |
| **Update installation** (`Atualizar instalação`) | Claude Code is missing or too old. Opens the official instructions. |
| **Remove** (`Remover`) | The integration is paused. |

The **More options** button (`Mais opções`) of each row has the rest: **Edit account** (`Editar conta`), **Update installation**, **Switch account** (`Trocar conta`, OpenRouter), **Turn off account** (`Desativar conta`) and **Remove account** (`Remover conta`). The Claude subscription also has **Use T3 Code limits** (`Usar cota do T3 Code`) and **Configure status line** (`Configurar linha de status`). See [Connect Claude Code](connect-claude.md#other-sources).

Use **+ Add account** (`+ Adicionar conta`) to track another tool. The Claude subscription and the Anthropic API are separate accounts and can both be on.

### Readings (`Leituras`)

| Option | What it does |
|---|---|
| **Refresh interval** (`Intervalo de consulta`) | How often the panel asks for the numbers: 15, 30 or 60 seconds. Each tool has its own pace, so not every request brings a new reading. |
| **Last check** (`Última consulta`) | When the panel last asked for the numbers. |
| **Last valid reading** (`Última leitura válida`) | When the most recent valid number arrived. |

To read everything right away, use the refresh button at the top of the panel (`F5`).

### Quotas for agents (`Cotas para agentes`)

**Allow access** (`Permitir consulta`) lets Claude Code, Codex and T3 Code see how much is left on each account and ask for a new reading. It starts turned off and exists only on Windows. The steps are in [Quotas for agents](agent-quotas.md).

### Initial setup (`Configuração inicial`)

**Redo the initial setup** (`Refazer a configuração inicial`) opens the first-run assistant again.

## Cards (`Cartões`)

- **Tool list:** turn each card on or off and choose the order, by dragging or with the arrow keys on the order control.
- **Show 5-hour limit** (`Mostrar limite de 5 horas`) and **Show weekly limit** (`Mostrar limite semanal`): apply to the cards, the edge bar and the USB screen.
- **Credits and API cost** (`Créditos e custo de API`): shows both, only credits (OpenRouter) or only cost (Anthropic API).

To hide a window on a single card, use that card's `⋯` menu.

## Appearance (`Aparência`)

| Option | What it does |
|---|---|
| **Panel look** (`Visual do painel`) | **Office** (animated voxel), **Retro** (three classic desks) or **Cards only**. |
| **Background** (`Plano de fundo`) | **Local time sky** or **Night**. |
| **Character animation** (`Animação dos personagens`) | Turns the characters' movement on or off. |
| **Office screen animation** (`Animação das telas do escritório`) | Turns the movement of the room screens on or off. |
| **Scale** (`Escala`) | From 80% to 120%. |
| **Border glow** (`Brilho das bordas`) | **None**, **Soft** or **Normal**. |
| **Text font** (`Fonte do texto`) | **Roboto**, **JetBrains Mono** or the **system font**. |
| **Title and number font** (`Fonte dos títulos e números`) | **Exo 2**, **Roboto** or **JetBrains Mono**. |

Online weather is paused. The office sky follows your local clock.

## Window (`Janela`)

| Option | What it does |
|---|---|
| **Always on top** (`Sempre no topo`) | Keeps the panel above other windows. |
| **Lock position** (`Fixar a posição`) | Prevents dragging the panel by accident. |
| **Start with Windows** (`Iniciar com o Windows`) | Opens QuotaDesk when you sign in to Windows. Available in packaged builds. |
| **Show top menu** (`Exibir menu superior`) | When off, the menu appears as the pointer reaches the top. |
| **Panel size** (`Tamanho do painel`) | **Desktop** or **Compact**. `F11` also switches. |
| **Edge bar** (`Barra lateral`) | Turns on the quota strip on the edge of the screen. |
| **Monitor** and **Edge** (`Borda`) | Where the bar sits: any monitor, left, right, top or bottom. |
| **Edge bar style** (`Estilo da barra lateral`) | **Minimal** (rings and bubble) or **Expanded** (list with bars). |
| **Pin the edge bar** (`Fixar a barra lateral`) | When off, it collapses and opens under the pointer. |

## USB screen (`Tela USB`)

| Option | What it does |
|---|---|
| **Turing USB screen** (`Tela USB Turing`) | Turns on the 3.5" screen (Turing Smart Screen or compatible). See [Mini monitor](use.md#mini-monitor-35-turing-screen-simulator). |
| **USB screen status** (`Estado da tela USB`) | Shows *connected on COMx*, *found on COMx, off* or *no USB screen found*. |
| **USB screen on its side** (`Tela USB deitada`) | Rotates the image 90° for a screen lying horizontally. |
| **Scan again** (`Procurar a tela de novo`) | Looks at the ports again. Close the manufacturer's software first. |
| **Simulate screen on this computer** (`Simular tela no computador`) | **Open preview** (`Abrir prévia`) shows the screen in a window, with zoom and paging. |
| **Tools per screen** (`Ferramentas por tela`) | 1, 2 or 3. Fewer tools make the numbers larger. |
| **Show characters on the USB screen** (`Mostrar personagens na tela USB`) | When off, the whole screen goes to bars and numbers. |
| **Information size** (`Tamanho das informações`) | **Default**, **Large** or **Extra large**, for reading at a distance. |
| **Show header on the USB screen** (`Mostrar cabeçalho na tela USB`) | Logo and time at the top. |
| **Page switch on the USB screen** (`Troca de página na tela USB`) | Every 5, 8, 12 or 20 seconds, or fixed on page 1. |
| **Tools shown on the USB screen** (`Ferramentas exibidas na tela USB`) | Pick only the ones you want there. |

## Alerts (`Avisos`)

| Option | What it does |
|---|---|
| **Sound on attention** (`Som ao pedir atenção`) | Plays a soft chime when an AI needs your answer or permission. |
| **Notify pending requests** (`Avisar pendências`) | Shows a Windows notification when Claude Code is waiting for you. |
| **Notify quota resets** (`Avisar renovação de cota`) | Tells you when a valid reading shows the quota has reset. |

## About (`Sobre`)

| Option | What it does |
|---|---|
| **Version** (`Versão`) | Shows the version, platform and build date. |
| **Check for updates** (`Verificar atualização`) | Asks GitHub for the latest version, only when you click. If there is a newer one, **Open release page** (`Abrir página da versão`) appears. |
| **Copy diagnostics** (`Copiar diagnóstico`) | Copies a technical summary without personal data or credentials. Nothing is sent. |

## Where preferences live

Preferences, accounts and window state live in **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` and `window-state.json`). Updating or reinstalling QuotaDesk preserves your local data. Never attach these files to issues or PRs.
