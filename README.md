<div align="center">

**Português** · [English](README.en.md)

![QuotaDesk: o escritório com uma sala para cada IA](docs/assets/loft-banner.jpg)

![Plataforma](https://img.shields.io/badge/plataforma-Windows%2010%2F11-0078D4)
![.NET](https://img.shields.io/badge/.NET-10-512BD4)
![Licença](https://img.shields.io/badge/licen%C3%A7a-MIT-green)
![Versão](https://img.shields.io/badge/vers%C3%A3o-0.4.0-orange)

**Saiba quanto ainda dá para usar das suas IAs, sem abrir nenhuma. Um escritório animado fica no canto da tela: cada IA tem um personagem, que trabalha quando ela trabalha, chama você quando ela precisa e avisa antes do limite acabar.**

![Painel do QuotaDesk com Codex, Claude Code e Antigravity trabalhando](docs/assets/screens/panel-working.png)

[Site do projeto](https://srbunnie.github.io/QuotaDesk/) · [Instalar](#instalar) · [Casos de uso](#casos-de-uso) · [Adicionar uma ferramenta](#adicionar-uma-ferramenta) · [Roteiro](ROADMAP.md)

</div>

> **Migração do desktop em andamento — Windows primeiro.** A versão publicada continua sendo a WinForms descrita nesta página. A implementação Tauri em [`apps/desktop`](apps/desktop/README.md) é a substituta em validação e ainda não deve ser tratada como versão de lançamento. O que ela traz está na página [Versão nova (Tauri)](https://srbunnie.github.io/QuotaDesk/docs/desktop.html). Acompanhe [paridade e pendências](apps/desktop/MIGRATION_STATUS.md). O dashboard segue adiado.

Cada IA tem uma sala no escritório e um personagem que digita quando ela trabalha, pensa quando espera por você, toma café ou cochila quando está parada e procura sinal no celular quando não há leitura. Enquanto trabalha, ele conta o que está fazendo, com o título da tarefa e a última ação ("Executou o comando"). Os cards mostram a cota de 5 horas e a semanal, o ritmo de gasto, quando a cota acaba nesse ritmo e quando renova.

> Todas as imagens desta página usam **dados simulados**.

## Instalar

**Um clique, sem compilar.** Abra o PowerShell e cole:

```powershell
irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
```

Baixa a última versão publicada em [Releases](../../releases/latest), instala em `%LOCALAPPDATA%\Programs\QuotaDesk`, cria atalhos no Menu Iniciar e na Área de Trabalho e abre o painel. Não precisa de administrador nem do .NET instalado. Se preferir, baixe [`QuotaDesk-win-x64.zip`](../../releases/latest/download/QuotaDesk-win-x64.zip), extraia e abra `QuotaDesk.exe`.

**Com o repositório baixado.** Baixe o repositório ([ZIP](../../archive/refs/heads/main.zip) ou `git clone`) e dê dois cliques em **`QuotaDesk.cmd`**. O menu abre e, se ninguém escolher nada em 8 segundos, abre o seu QuotaDesk:

| Opção | Linha de comando | O que faz |
|---|---|---|
| 1 | `QuotaDesk.cmd abrir` | Abre o app instalado. Se ainda não houver um, instala a última versão publicada, sem compilar. |
| 2 | `QuotaDesk.cmd atualizar` | Compara com a última Release e instala se houver versão nova (`reinstalar` instala mesmo assim). |
| 3 | `QuotaDesk.cmd dev` | Compila o código atual e abre o [ambiente de desenvolvimento](#ambientes). |
| 4 | `QuotaDesk.cmd homolog` | Compila o código atual e abre a [homologação](#ambientes). |
| 5 | `QuotaDesk.cmd codigo` | Compila este código e instala na versão pessoal (veja abaixo). |
| 6 | `QuotaDesk.cmd parar` | Fecha o desenvolvimento e a homologação. |

Atualizar ou reinstalar troca só a pasta do programa; preferências, logins e histórico ficam em `%LOCALAPPDATA%\AIUsageMonitor`.

A opção 5 (também `QuotaDesk.cmd -NoInstall` ou `-Package`):

1. procura o SDK do .NET 10 e, se faltar, baixa o instalador oficial da Microsoft, confere a assinatura digital e instala só para o seu usuário;
2. compila, confere se o Windows permite rodar o binário novo, guarda a instalação anterior e instala;
3. cria os atalhos e abre o painel.

O executável não é assinado digitalmente. Na primeira execução o Windows pode mostrar *O Windows protegeu o computador*: clique em **Mais informações › Executar assim mesmo**. Antivírus e Smart App Control podem bloquear compilações novas; nesse caso o instalador para sem mexer na versão instalada.

## O que acompanha

| Ferramenta | Dados | De onde vem |
|---|---|---|
| **Codex** | cotas de 5 horas e semanal, estado | `codex app-server` (`account/rateLimits/read`) e logs locais de sessão |
| **Claude Code** | cotas de 5 horas e semanal, estado em tempo real, pedidos de permissão | statusLine do Claude Code, histórico do app Claude e hooks locais |
| **Antigravity** | cotas por grupo de modelos | servidor local do próprio Antigravity |
| **Magnific** (card Criativos) | saldo de créditos e ritmo de gasto | MCP oficial da Magnific, com login no navegador |
| **OpenRouter** | saldo de créditos e ritmo de gasto | MCP oficial da OpenRouter, com login no navegador |
| **Figma** | disponibilidade global do serviço | página pública de status |

`~` marca valores estimados. Leituras antigas aparecem como desatualizadas e uma fonte que muda de formato vira "sem sinal" — o QuotaDesk nunca inventa um número.

## Casos de uso

**Não estourar a cota no meio de uma tarefa.** A barra de cada card tem uma marca de ritmo: se você está gastando mais rápido do que a janela permite, o card avisa "nesse ritmo a cota acaba ~16:08, antes de renovar". Dá tempo de trocar de ferramenta antes de travar.

![Cota de 5 horas do Codex esgotada, Claude a 93% e uma pendência de permissão](docs/assets/screens/panel-waiting.png)

**Saber quando um agente está esperando por você.** Quando uma sessão do Claude Code pede permissão ou faz uma pergunta, o personagem fica pensando, o card ganha um selo com o número de pendências e o Windows mostra uma notificação; clique nela para ver a lista. Com vários terminais abertos, você vê qual precisa de você sem procurar.

**Escolher a ferramenta certa para a próxima tarefa.** Codex sem cota de 5 horas, Claude com folga na semanal, Antigravity com o Gemini livre: o painel mostra tudo lado a lado. Uma cota esgotada vira uma placa "PAUSA ATÉ 18:35" na sala; a semanal esgotada deixa a cadeira vazia com "VOLTO SÁB 15:47".

**Acompanhar créditos pré-pagos.** Para Magnific e OpenRouter, o card mostra o saldo, quanto você gasta por dia e quando o saldo acaba nesse ritmo.

**Ver de relance, sem abrir nada.** A barra na borda da tela fica colada em qualquer canto de qualquer monitor e fica sempre por cima do painel. Ao passar o mouse, abre um balão com os limites, o ritmo e a previsão; clique no balão para alternar entre "renova em" e "esgota em". O ícone da bandeja tem um medidor por ferramenta.

<p align="center"><img src="docs/assets/screens/notch.png" alt="Balão da barra na borda da tela com as cotas do Claude Code e a previsão de quando acabam" width="382"></p>

**Um painel dedicado numa telinha.** Uma tela USB-C de 3,5" (Turing Smart Screen e clones) ou um monitor pequeno vira um mini painel permanente, que pagina as ferramentas sozinho. Só as partes que mudam são enviadas pelo cabo, então a animação fica fluida, e dá para deixar a tela deitada.

<p align="center">
<img src="docs/assets/screens/mini-landscape.png" alt="Mini monitor 480x320 com três ferramentas" width="480">
<img src="docs/assets/screens/mini-portrait.png" alt="Mini monitor 320x480 em retrato" width="213">
</p>

**Deixar o escritório bonito o dia todo.** As janelas mostram o céu real da sua cidade (opcional, via Open-Meteo): amanhecer, sol, chuva, tempestade, lua na fase certa.

<p align="center">
<img src="docs/assets/screens/sky-sunset.png" alt="O escritório ao pôr do sol" width="32%">
<img src="docs/assets/screens/sky-storm.png" alt="O escritório durante uma tempestade" width="32%">
<img src="docs/assets/screens/idle-sleep.png" alt="Personagens ociosos cochilando à noite" width="32%">
</p>

## Configurar cada ferramenta

O passo a passo de cada uma, com o que fazer quando algo não aparece, está em **[tutoriais/conectar-ferramentas.md](tutoriais/conectar-ferramentas.md)**. Em resumo:

- **Codex:** basta ter o Codex CLI ou o app desktop instalado e logado. O executável é procurado em `AI_MONITOR_CODEX_EXE`, no `PATH` e na pasta do app.
- **Claude Code:** a cota exata vem do statusLine, que só roda no Claude Code de terminal. Mescle `claude-settings-additions.template.json` no seu `%USERPROFILE%\.claude\settings.json` (faça backup e troque `{{PASTA_DO_PROJETO}}` pela pasta onde está o `claude-statusline.ps1`: a do app instalado ou `src/QuotaDesk`). Isso liga o statusLine e os hooks do estado em tempo real. Para atualizar a cota quando você só usa o app Claude, abra o menu do card do Claude › **Abrir Claude Code no terminal**.
- **Antigravity:** abra o Antigravity; a cota aparece sozinha enquanto ele está aberto.
- **Magnific e OpenRouter:** **Conectar** no menu da bandeja ou na central, e faça o login no navegador. **Trocar conta…** no card esquece o login atual.
- **Clima (opcional):** menu da bandeja › Cidade do clima.
- **Idioma:** **Configurações › Geral › Idioma / Language** (Automático / Português / English), também no menu da bandeja; o app reinicia para aplicar.

<p align="center"><img src="docs/assets/screens/settings.png" alt="Janela de configurações" width="440"></p>

## Privacidade e segurança

- Não há telemetria, conta QuotaDesk, sincronização em nuvem nem envio de prompts; o app nunca chama modelos. As conexões de uso consultam dados do provedor somente quando você pede **Atualizar**.
- As conexões de assinatura Claude/Codex leem limites locais já expostos pelos próprios apps. A conexão opcional **Anthropic API** envia sua chave Admin/Analytics e o intervalo solicitado diretamente a `https://api.anthropic.com`; recebe agregados de tokens/custo, nunca prompts ou respostas. Ela não lê a chave já guardada pelo Claude Code.
- O receptor de hooks escuta só em `127.0.0.1:32871` e recusa requisições vindas de páginas web. Do corpo dos hooks usa apenas o id da sessão, o nome da ferramenta, o tipo de notificação e o nome da pasta; nada é gravado.
- O token de sessão do Antigravity fica só em memória. Os logins da Magnific e da OpenRouter são guardados com DPAPI (só o seu usuário do Windows consegue lê-los).
- Outros destinos de rede: `https://mcp.magnific.com`, `https://mcp.openrouter.ai/mcp`, `https://status.figma.com`, `https://api.open-meteo.com` e `https://geocoding-api.open-meteo.com` (clima opcional; recebe localidade/coordenadas).
- As conexões ficam em `%LOCALAPPDATA%\AIUsageMonitor` (ou na pasta isolada do ambiente): `usage-connections.json` e uma credencial `usage-credential-<id>.dat` protegida por DPAPI por conexão. A fundação SQLite `usage.db` não recebe dados de uso nesta etapa; ela não guarda prompts, respostas ou payload bruto.

Abra **Provedores** na Central de controle para adicionar conexões. Um provider pode ter conexões independentes: Claude subscription e Anthropic API ficam em linhas separadas, cada uma com seu modo de cobrança, estado e configuração local. O painel consolidado de custo, tokens e limites será entregue em uma próxima etapa.

Falhas de segurança: veja o [SECURITY.md](SECURITY.md).

## Adicionar uma ferramenta

Para agentes de código, o roteiro completo, com as regras do projeto e o esqueleto do adaptador, está no **[AGENTS.md](AGENTS.md#tutorial-adicionar-uma-ferramenta)**. Codex, Cursor e outros leem esse arquivo sozinhos; o Claude Code o recebe pelo `CLAUDE.md`.

A skill [`skills/add-provider`](skills/add-provider/SKILL.md) ensina um agente (Claude Code, Codex…) a colocar uma ferramenta nova de ponta a ponta: o adaptador em C#, a sala no escritório e o personagem com 12 poses. Ela traz os prompts de geração, as regras de chroma-key e os scripts que recortam, alinham e validam a arte:

```bash
python skills/add-provider/scripts/add_room.py --id cursor --room cursor-room.png --seat 182
python skills/add-provider/scripts/cut_poses.py --id cursor --sheet cursor-sheet.png --sheet2 cursor-sheet2.png
python skills/add-provider/scripts/validate_assets.py
```

Para usar no Claude Code, copie a pasta para `.claude/skills/` (ou `~/.claude/skills/`) e peça "adicione o Cursor ao QuotaDesk".

## Estrutura do código

Tudo fica em `src/QuotaDesk` (projeto `AIUsageMonitor.csproj`, assembly `QuotaDesk`). Dependências NuGet: `ModelContextProtocol.Core`, `System.IO.Ports` e `Microsoft.Data.Sqlite`.

| Arquivos | Papel |
|---|---|
| `Program.cs`, `MonitorContext.cs`, `AppPaths.cs` | entrada, instância única, pasta de dados de cada ambiente, bandeja, timers e ciclo de vida |
| `Models.cs`, `ProviderModule.cs`, `ProviderCategories.cs`, `ProviderPresentation.cs` | contrato `IAgentSource` / `AgentStatus`, catálogo de provedores, ordem e visibilidade |
| `*Agent.cs`, `CodexClient.cs`, `ClaudeIntegration.cs`, `ClaudeQuota.cs`, `OpenRouterMcpClient.cs`, `OpenRouterTokenCache.cs`, `CreditUsage.cs` | leitura de cada ferramenta |
| `Usage*`, `AnthropicApiUsageSource.cs`, `ClaudeSubscriptionUsageSource.cs` | conexão local e fundação de histórico agregado SQLite; painéis ficam para etapa futura |
| `RenewalWatcher.cs` | avisos de renovação e `AppSettings` (`settings.json`) |
| `MonitorForm*.cs`, `SettingsForm.cs`, `LauncherForm.cs`, `DockForm.cs`, `NotchForm.cs`, `MiniScreen.cs`, `SerialMiniScreen.cs`, `UsbSerialScreen.cs` | janelas e superfícies |
| `SharedOfficeScene.cs`, `ClassicOffice.cs`, `PixelOffice.cs`, `OfficeViewport.cs`, `SkyService.cs`, `Theme.cs`, `PixelFont.cs`, `TrayIconRenderer.cs`, `LucideIcons.cs` | cena, céu, cores e desenho |
| `*Checks.cs`, `LoftReview.cs`, `MiniOfficePreview.cs` | autotestes e prévias |
| `build.ps1`, `install-shortcuts.ps1`, `claude-statusline.ps1` | build, atalhos e integração com o Claude Code |

### Autotestes

Usam dados simulados e preferências isoladas:

```powershell
QuotaDesk.exe --selftest-stability <pasta>
QuotaDesk.exe --selftest-office <pasta>
QuotaDesk.exe --selftest-office-navigation <pasta>
QuotaDesk.exe --selftest-claude <arquivo.txt>
QuotaDesk.exe --preview <pasta>      # painel, céus, barra na borda e bandeja com dados simulados
```

### Ambientes

O app instalado é o seu QuotaDesk de uso diário: `%LOCALAPPDATA%\Programs\QuotaDesk`, com dados em `%LOCALAPPDATA%\AIUsageMonitor`. Para desenvolver sem arriscar esses dados, abra o código atual num ambiente isolado, que roda ao lado dele:

```powershell
scripts\env.ps1 dev                  # dados vazios, nada real
scripts\env.ps1 homolog              # cópia dos seus dados reais (sem os logins), para testar a versão candidata
scripts\env.ps1 homolog -FreshData   # recopia os dados pessoais
scripts\env.ps1 dev -Stop            # fecha o ambiente
```

Cada ambiente tem programa, pasta de dados (`AIUsageMonitor-dev`, `AIUsageMonitor-homolog`) e trava de instância única próprios, e aparece na bandeja como `QuotaDesk [dev]` ou `QuotaDesk [homolog]`. Eles nunca alteram a inicialização com o Windows. A cota do Claude vem do mesmo cache do statusLine, só para leitura. O estado ao vivo dos hooks continua com a versão instalada.

Para qualquer build, `QUOTADESK_DATA_DIR=<pasta>` escolhe a pasta de dados, e `--test-instance` sozinho usa `AIUsageMonitor-Test`.

Fluxo sugerido: `feature/*` → `scripts\env.ps1 dev` → branch `release/x.y` → alguns dias em `homolog` → merge na `main`, tag e Release → a versão pessoal se atualiza pelo `install.ps1`. Branches de trabalho ficam locais. O que for particular (notas, rascunhos de arte) vai para um repositório privado, nunca para uma branch deste: uma branch enviada aqui fica pública.

## Contribuir

Issues e pull requests são bem-vindos. Antes de abrir um PR, rode os autotestes e ative os hooks que barram chaves e dados pessoais:

```powershell
git config core.hooksPath .githooks
```

Nunca anexe `settings.json`, arquivos `*.dat`, o `error.log` ou capturas com dados da sua conta. As regras completas estão em [SECURITY.md](SECURITY.md#regras-do-repositório).

## Créditos e licença

- **Autores:** uma parceria entre [@edirsooo](https://github.com/edirsooo) e [@srbunnie](https://github.com/srbunnie). Open source e livre para uso e personalização.
- **Código:** licença [MIT](LICENSE).
- **Arte:** todas as ilustrações do app — as salas do escritório, os personagens e suas poses — foram geradas com IA no Magnific.
- **Ícones:** [Lucide](https://lucide.dev) (ISC), em `src/QuotaDesk/assets/lucide`.
- **Fontes:** JetBrains Mono, Roboto, Exo 2, Geist Pixel e Jersey 25, do [Google Fonts](https://fonts.google.com), sob a SIL Open Font License 1.1. Ficam em `src/QuotaDesk/assets/fonts`, com as licenças.
- **Marcas:** os nomes e logos de Claude, Codex/ChatGPT, Antigravity, Figma, Magnific e OpenRouter pertencem a seus donos e aparecem só para identificar cada serviço. O QuotaDesk é independente e não é afiliado a nenhum deles.
