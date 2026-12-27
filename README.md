<div align="center">

**Português** · [English](README.en.md)

![QuotaDesk: o escritório com uma sala para cada IA](docs/assets/loft-banner.jpg)

![Plataforma](https://img.shields.io/badge/plataforma-Windows%2010%2F11-0078D4)
![Tauri](https://img.shields.io/badge/Tauri-2%20%C2%B7%20Rust-24C8DB)
![Licença](https://img.shields.io/badge/licen%C3%A7a-MIT-green)
![Versão](https://img.shields.io/badge/vers%C3%A3o-0.5.1-orange)

**Saiba quanto ainda dá para usar das suas IAs, sem abrir nenhuma. Um escritório animado fica no canto da tela: cada IA tem um personagem, que trabalha quando ela trabalha, chama você quando ela precisa e avisa antes do limite acabar.**

![Painel do QuotaDesk com Codex, Claude Code e Antigravity trabalhando](docs/assets/screens/panel-working.png)

[Site do projeto](https://srbunnie.github.io/QuotaDesk/) · [Instalar](#instalar) · [Casos de uso](#casos-de-uso) · [Adicionar uma ferramenta](#adicionar-uma-ferramenta) · [Roteiro](ROADMAP.md)

</div>

> **Nova versão desktop (Tauri 2 + Rust).** A versão principal agora é a implementação em [`apps/desktop`](apps/desktop/README.md), mais leve, com configurações em 6 abas, suporte a 9 ferramentas, visual Retrô, customização e simulador de tela Turing 3,5" e instaladores dedicados. A edição anterior em **.NET 10.0 WinForms** (`src/QuotaDesk`, `v0.4.0`) segue preservada em uma branch legada dedicada para depreciação gradual.

Cada IA tem uma sala no escritório e um personagem que digita quando ela trabalha, pensa quando espera por você, toma café ou cochila quando está parada e procura sinal no celular quando não há leitura. Enquanto trabalha, os cards mostram a cota de 5 horas e a semanal, o ritmo de gasto, quando a cota acaba nesse ritmo, quando renova e os **créditos de reset** disponíveis (quando fornecidos pela conta, como no Codex).

> Todas as imagens desta página usam **dados simulados**.

## Instalar

### macOS

O pacote universal de prévia pode ser [compilado localmente](apps/desktop/README.md#compilar-para-macos) para Apple Silicon e Intel com macOS 14 ou mais recente. A distribuição pública com assinatura Developer ID e notarização está pendente.

### Windows

**Um clique, sem compilar.** Abra o PowerShell e cole:

```powershell
irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
```

Baixa o pacote portátil mais recente em [Releases](../../releases/latest), instala em `%LOCALAPPDATA%\Programs\QuotaDesk`, cria atalhos no Menu Iniciar e na Área de Trabalho e abre o painel — sem precisar de administrador.

Se preferir escolher o formato em [Releases](../../releases/latest):
- **Instalador Windows (`.exe` NSIS):** `QuotaDesk-0.5.1-win-x64-setup.exe` — instala por usuário (sem administrador), com runtime WebView2 offline embutido e opção de iniciar com o Windows.
- **Instalador MSI:** `QuotaDesk-0.5.1-win-x64.msi` — instalador corporativo/por máquina (`perMachine`).
- **Portátil (`.zip`):** [`QuotaDesk-win-x64.zip`](../../releases/latest/download/QuotaDesk-win-x64.zip) — extraia e abra `QuotaDesk.exe`.

**Compilar e empacotar a partir do repositório.** Requer Node.js e toolchain Rust (`stable` + MSVC no Windows):

```powershell
cd apps/desktop
npm install
npm run dev              # executa em modo desenvolvimento
npm run package:windows  # gera .exe, .zip portátil, -setup.exe, .msi e SHA256SUMS.txt em dist/
```

Preferências, banco local SQLite e conexões criptografadas ficam em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`; atualizar ou reinstalar preserva os dados locais. *(A edição legada em .NET 10.0 continua acessível via `QuotaDesk.cmd` / `src/QuotaDesk` apenas enquanto existir na transição.)*

O executável não é assinado digitalmente. Na primeira execução o Windows pode mostrar *O Windows protegeu o computador*: clique em **Mais informações › Executar assim mesmo**.

## O que acompanha

| Ferramenta | Dados | De onde vem |
|---|---|---|
| **Codex** | cotas de 5 horas e semanal, créditos de reset (`↻ N`) e estado | `codex app-server` (`account/rateLimits/read`) e logs locais de sessão |
| **Claude Code** | cotas de 5 horas e semanal, estado em tempo real e pendências | statusLine do Claude Code, histórico do app Claude, hooks locais e opcional **Anthropic API** (custo 30d) |
| **Antigravity** | cotas por grupo de modelos e estado | servidor local `127.0.0.1` (`--csrf_token` ou descoberta `daemon/hub_*.json` / `ls_*.json` no 2.34+) |
| **Magnific** (card Criativos) | saldo de créditos e consumo | MCP oficial da Magnific (`account_balance`), com login no navegador |
| **OpenRouter** | saldo/limite da chave e consumo | MCP oficial da OpenRouter (`get-credits` com fallback `get-current-key`), com login no navegador |
| **Figma** | disponibilidade global do serviço | página pública de status (`Figma Agent`) |
| **Cursor** | cota de uso e renovação | leitor local somente leitura |
| **Kimi Code** | cota de uso e renovação | leitor local somente leitura |
| **OpenCode Go** | cota de uso e renovação | leitor local somente leitura |

`~` marca valores estimados. Leituras antigas aparecem como desatualizadas e uma fonte que muda de formato vira "sem sinal" — o QuotaDesk nunca inventa um número.

## Casos de uso

**Não estourar a cota no meio de uma tarefa.** A barra de cada card tem uma marca de ritmo: se você está gastando mais rápido do que a janela permite, o card avisa "nesse ritmo a cota acaba ~16:08, antes de renovar". Dá tempo de trocar de ferramenta antes de travar. Quando o plano tem **resets extras** (como no Codex), o badge `↻ N` mostra quantos estão disponíveis e quando expiram.

![Cota de 5 horas do Codex esgotada, Claude a 93% e uma pendência de permissão](docs/assets/screens/panel-waiting.png)

**Saber quando um agente está esperando por você.** Quando uma sessão do Claude Code pede permissão ou faz uma pergunta, o personagem fica pensando, o card ganha um selo com o número de pendências e o Windows mostra uma notificação; clique nela para ver a lista.

**Visual Retrô ou Escritório moderno.** Alterne em **Configurações › Aparência** entre o **Escritório** moderno, o visual **Retrô** clássico de três mesas ou **Só os cartões**, além de personalizar fonte, brilho e escala (80% a 120%).

![Visual Retrô clássico de três mesas com os cards numéricos originais](docs/assets/screens/panel-retro.png)

**Acompanhar créditos pré-pagos e API.** Para Magnific e OpenRouter (inclusive chaves pessoais não-admin via `get-current-key`), o card mostra o saldo, o limite configurado e o consumo; no Claude, é possível adicionar também uma conexão **Anthropic API** independente para acompanhar o gasto de 30 dias.

**Ver de relance, sem abrir nada.** A barra lateral minimalista (estilo notch, com resposta instantânea on/off) fica colada em qualquer borda de qualquer monitor. Ao passar o mouse, abre os anéis duplos por ferramenta e um balão com limites, ritmo, resets e previsão; clique com o botão direito para fixar, trocar de estilo ou desligar. O ícone da bandeja também exibe um medidor por ferramenta.

<p align="center"><img src="docs/assets/screens/notch.png" alt="Balão da barra na borda da tela com as cotas do Claude Code e a previsão de quando acabam" width="400"></p>

**Um painel dedicado numa telinha (com simulador no PC).** Uma tela USB-C de 3,5" (Turing Smart Screen e clones, via CH340) vira um mini painel permanente com paginação automática. É possível ocultar personagens, esconder o cabeçalho, escolher 1, 2 ou 3 providers por tela, escalar o texto para leitura à distância e abrir o **Simulador Turing 3,5"** diretamente no computador antes de enviar para o hardware.

<p align="center">
<img src="docs/assets/screens/mini-landscape.png" alt="Mini monitor 480x320 com três ferramentas" width="460">
<img src="docs/assets/screens/mini-portrait.png" alt="Mini monitor 320x480 em retrato" width="205">
</p>

<p align="center"><img src="docs/assets/screens/turing-sim.png" alt="Simulador Turing 3,5 polegadas no desktop exibindo a prévia 480x320" width="480"></p>

**Deixar o escritório bonito o dia todo.** As janelas mostram o céu real de qualquer lugar do planeta (opcional, via Open-Meteo com fallback MET Norway CC BY 4.0): amanhecer, sol, nuvens, chuva, tempestade com relâmpagos, neve e lua na fase certa.

<p align="center">
<img src="docs/assets/screens/sky-sunset.png" alt="O escritório ao pôr do sol" width="32%">
<img src="docs/assets/screens/sky-storm.png" alt="O escritório durante uma tempestade" width="32%">
<img src="docs/assets/screens/idle-sleep.png" alt="Personagens ociosos cochilando à noite" width="32%">
</p>

## Configurar cada ferramenta

O passo a passo de cada uma, com o que fazer quando algo não aparece, está em **[tutoriais/conectar-ferramentas.md](tutoriais/conectar-ferramentas.md)**. Em resumo:

- **Codex:** basta ter o Codex CLI ou o app desktop instalado e logado. O executável é procurado em `AI_MONITOR_CODEX_EXE`, no `PATH` e na pasta do app.
- **Claude Code:** a cota exata vem do `statusLine`, que roda no Claude Code de terminal. Aponte o `statusLine` em `%USERPROFILE%\.claude\settings.json` para `%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1` (script mantido automaticamente pelo app) e opcionalmente mescle os `hooks` para estado em tempo real. Veja [Conectar o Claude Code](https://srbunnie.github.io/QuotaDesk/docs/connect-claude.html).
- **Antigravity:** abra o Antigravity; a cota aparece sozinha enquanto ele está aberto (inclui descoberta `daemon/hub_*.json` e `ls_*.json` no 2.34+).
- **Magnific e OpenRouter:** use **Configurações › Conexões › + Adicionar** (ou o menu do card) e faça o login no navegador. **Trocar conta…** no card esquece o login atual.
- **Clima (opcional):** **Configurações › Conexões › Clima** (busque sua cidade ou digite coordenadas).
- **Configurações (6 abas):** Geral, Conexões, Monitores, Aparência, Avisos e Dados.

<p align="center"><img src="docs/assets/screens/settings.png" alt="Janela de configurações v0.5.1 com as seis abas" width="470"></p>

## Privacidade e segurança

- Não há telemetria, conta QuotaDesk, sincronização em nuvem nem envio de prompts; o app nunca chama modelos. As conexões de uso consultam dados do provedor somente quando você pede **Atualizar**.
- As conexões de assinatura Claude/Codex leem limites locais já expostos pelos próprios apps. A conexão opcional **Anthropic API** envia sua chave Admin/Analytics e o intervalo solicitado diretamente a `https://api.anthropic.com`; recebe agregados de tokens/custo, nunca prompts ou respostas. Ela não lê a chave já guardada pelo Claude Code.
- O receptor de hooks escuta só em `127.0.0.1:32871` e recusa requisições vindas de páginas web. Do corpo dos hooks usa apenas o id da sessão, o nome da ferramenta, o tipo de notificação e o nome da pasta; nada é gravado.
- O token de sessão do Antigravity fica só em memória e é descartado após a leitura. Os logins da Magnific e da OpenRouter são guardados com DPAPI (só o seu usuário do Windows consegue lê-los).
- Outros destinos de rede: `https://mcp.magnific.com`, `https://mcp.openrouter.ai/mcp`, `https://status.figma.com`, `https://api.open-meteo.com`, `https://geocoding-api.open-meteo.com` e `https://api.met.no` (clima opcional; recebe posição arredondada para ~1 km).
- As conexões e preferências do app Tauri ficam em `%LOCALAPPDATA%\com.quotadesk.opensource.dev` (`quotadesk.sqlite3` com credenciais protegidas por DPAPI e `window-state.json`). Nenhum prompt ou resposta é armazenado.

Abra **Configurações › Conexões › Gerenciar** (ou `+ Adicionar`) para adicionar conexões. Um provider pode ter conexões independentes: Claude subscription e Anthropic API ficam em linhas separadas, cada uma com seu modo de cobrança, estado e configuração local.

Falhas de segurança: veja o [SECURITY.md](SECURITY.md).

## Adicionar uma ferramenta

Para agentes de código, o roteiro completo, com as regras do projeto e o esqueleto do adaptador, está no **[AGENTS.md](AGENTS.md#tutorial-adicionar-uma-ferramenta)**. Codex, Cursor e outros leem esse arquivo sozinhos; o Claude Code o recebe pelo `CLAUDE.md`.

A skill [`skills/add-provider`](skills/add-provider/SKILL.md) ensina um agente (Claude Code, Codex…) a colocar uma ferramenta nova de ponta a ponta: o leitor, a sala no escritório e o personagem com 12 poses. Ela traz os prompts de geração, as regras de chroma-key e os scripts que recortam, alinham e validam a arte:

```bash
python skills/add-provider/scripts/add_room.py --id cursor --room cursor-room.png --seat 182
python skills/add-provider/scripts/cut_poses.py --id cursor --sheet cursor-sheet.png --sheet2 cursor-sheet2.png
python skills/add-provider/scripts/validate_assets.py
```

Para usar no Claude Code, copie a pasta para `.claude/skills/` (ou `~/.claude/skills/`) e peça "adicione o Cursor ao QuotaDesk".

## Estrutura do código

O app desktop principal fica em `apps/desktop` (Tauri 2 + Rust em `src-tauri` e UI em `ui/`). A versão legada em C# .NET 10.0 WinForms permanece temporariamente em `src/QuotaDesk` para preservação histórica em branch própria antes da depreciação.

| Caminho | Papel |
|---|---|
| `apps/desktop/src-tauri/src/lib.rs`, `main.rs`, `startup.rs` | entrada Tauri, instância única, bandeja, barra lateral, simulador Turing, preferências e ciclo de vida |
| `apps/desktop/src-tauri/src/{codex,claude,claude_hooks,antigravity,cursor,kimi,opencode,figma,mcp}.rs` | leitura de cotas, hooks, descoberta local e OAuth/MCP |
| `apps/desktop/src-tauri/src/{connections,profile_storage,renewals,turing}.rs` | SQLite/DPAPI, migração segura de perfil, alertas de renovação e protocolo USB Turing RGB565 |
| `apps/desktop/ui/{index.html,loft.js,styles.css,dock.*,turing-model.js,turing-preview.*}` | escritório voxel/retrô, barra lateral minimalista, configurações em 6 abas e simulador Turing |
| `apps/desktop/scripts/{test-windows.ps1,package-windows.ps1}` | suíte de testes Rust e empacotamento Windows (`.exe`, `.zip`, `-setup.exe`, `.msi`) |
| `src/QuotaDesk` *(legado .NET 10.0)* | implementação WinForms original preservada durante a transição de branch |

### Testes e empacotamento

```powershell
# Testes unitários Rust e testes da interface JS
powershell -ExecutionPolicy Bypass -File apps\desktop\scripts\test-windows.ps1
npm --prefix apps/desktop run test:ui

# Gerar executável standalone, ZIP portátil e instaladores (NSIS + MSI) em dist/
npm --prefix apps/desktop run package:windows

# Verificação de segredos e dados pessoais antes de commitar
powershell -ExecutionPolicy Bypass -File scripts\scan-leaks.ps1 -All
```

## Contribuir

Issues e pull requests são bem-vindos. Antes de abrir um PR, rode os autotestes e ative os hooks que barram chaves e dados pessoais:

```powershell
git config core.hooksPath .githooks
```

Nunca anexe `settings.json`, arquivos `*.dat`, o `error.log` ou capturas com dados da sua conta. As regras completas estão em [SECURITY.md](SECURITY.md#regras-do-repositório).

## Créditos e licença

- **Autores:** uma parceria entre [@edirsooo](https://github.com/edirsooo) e [@srbunnie](https://github.com/srbunnie). Open source e livre para uso e personalização.
- **Contribuições:** [@hfabio](https://github.com/hfabio), com correções para macOS, e [@ckuf1st](https://github.com/ckuf1st), com o histórico de uso.
- **Código:** licença [MIT](LICENSE).
- **Arte:** todas as ilustrações do app — as salas do escritório, os personagens e suas poses — foram geradas com IA no Magnific.
- **Ícones:** [Lucide](https://lucide.dev) (ISC), em `src/QuotaDesk/assets/lucide`.
- **Fontes:** JetBrains Mono, Roboto, Exo 2, Geist Pixel e Jersey 25, do [Google Fonts](https://fonts.google.com), sob a SIL Open Font License 1.1. Ficam em `src/QuotaDesk/assets/fonts`, com as licenças.
- **Marcas:** os nomes e logos de Claude, Codex/ChatGPT, Antigravity, Figma, Magnific e OpenRouter pertencem a seus donos e aparecem só para identificar cada serviço. O QuotaDesk é independente e não é afiliado a nenhum deles.
