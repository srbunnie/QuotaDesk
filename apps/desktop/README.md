# QuotaDesk desktop (Tauri)

Esta pasta contém a versão Tauri do QuotaDesk. O Windows tem instaladores publicados. O macOS tem um pacote de prévia para compilação local, e o Linux está no roteiro.

A janela flutuante usa a placa e os sprites reais do Loft. Ela abre perto da bandeja, pode ser movida, fixada, compactada ou ocultada. A navegação percorre as seis salas em dois grupos de três. O cabeçalho mostra sempre os botões de avisos, som, fixar posição, sempre no topo, atualizar (F5), compactar (F11), minimizar para a bandeja, configurações (engrenagem) e sair. As configurações também abrem pelo menu da bandeja. O adaptador de atividade do Codex lê apenas marcadores dos logs locais recentes e não guarda o conteúdo das sessões. A cota do Codex é consultada pelo `codex app-server` local, limitada a uma tentativa por minuto e exibida no cartão do provider.

O cadastro de conexões também já usa o armazenamento local: métodos de cobrança são conexões distintas, para permitir assinatura e API simultâneas.

A cota do Claude por assinatura vem de duas fontes locais, combinadas como no WinForms:

1. **Linha de status do Claude Code (exata):** depois de cada resposta numa sessão no terminal, o Claude Code passa ao script `claude-statusline.ps1` os limites da conta, com percentual e horário de renovação de 5 h e da semana. O script grava só esses números, com o horário da leitura, em `claude-limits.json` na pasta do perfil. Não lê credenciais e não envia nada. O app mantém uma cópia do script na pasta do perfil (`%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1`). Para ativar, acrescente ao `~/.claude/settings.json`:

   ```json
   "statusLine": { "type": "command", "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<seu-usuario>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\"" }
   ```

   Troque `<seu-usuario>` pelo seu usuário do Windows; o JSON não expande `%LOCALAPPDATA%`. No macOS, o app mantém `claude-statusline.sh` (lê o JSON com o `plutil` do sistema) e a chave fica:

   ```json
   "statusLine": { "type": "command", "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\"" }
   ```

   A leitura vale como atual por 30 minutos.
2. **Histórico do app Claude de desktop:** amostras a cada ~15 minutos, gravadas só enquanto o app está aberto, sem horário de renovação. Serve de reserva.

Vence a leitura mais recente. Quando o histórico é mais novo, ele é mostrado, mas mantém o horário de renovação exato que a linha de status conhece. Uma janela já renovada é descartada até a próxima leitura. Os percentuais ficam só em memória, com cache de 45 segundos. O botão **Verificar** consulta localmente Codex, Claude por assinatura e Antigravity. No Windows, credenciais Anthropic são protegidas com DPAPI; o teste dessa API só ocorre quando acionado pelo usuário.

O estado em tempo real do Claude Code usa hooks HTTP locais em `127.0.0.1:32871`. Para ativá-los, mescle o objeto `hooks` de [claude-code-hooks.template.json](claude-code-hooks.template.json) no `~/.claude/settings.json` (no Windows, `%USERPROFILE%\.claude\settings.json`), preservando as demais configurações e hooks já existentes; reinicie o Claude Code depois. O Tauri guarda em memória apenas o estado resumido, o nome curto do projeto e o tipo de espera. Prompts, caminhos completos e argumentos de ferramentas são descartados. Se a edição do QuotaDesk WinForms estiver aberta ao mesmo tempo, ela pode ocupar a mesma porta; use apenas uma edição enquanto valida os hooks.

Nas configurações, **Avisos** controla as notificações locais quando uma sessão do Claude Code passa a aguardar permissão ou resposta. A opção começa ligada e fica salva nas preferências locais. Cada transição para espera gera no máximo um aviso. No Windows, as notificações do sistema só aparecem na versão instalada; `npm run dev` não é suficiente para validá-las. A segunda opção acompanha as renovações das cotas semanais e de cinco horas do Codex e Claude; usa o horário de reset conhecido ou uma queda clara no percentual, e ignora o Antigravity para não tratar a troca de grupo como renovação. O botão **Aguardando** abre a lista em memória das sessões Claude Code pendentes, permite dispensar uma sessão ou todas e mostra apenas nome curto do projeto, tipo e horário aproximado; não expõe IDs, prompts nem caminhos.

O intervalo de consulta dos providers pode ser ajustado localmente para 15, 30 ou 60 segundos, reduzindo as leituras periódicas. A preferência fica no arquivo local de configurações; a cadência de oito segundos da tela Turing e os caches próprios de cada provider não mudam.

Também é possível solicitar uma atualização imediatamente pelo botão ↻ na janela ou com F5, como no WinForms. A ação relê Codex, Claude e Antigravity nas fontes locais. Magnific, OpenRouter e o status público do Figma mantêm seus caches próprios para evitar consultas remotas repetidas.

Providers ocultos nas configurações não iniciam consultas periódicas de cota/status remoto. Ao reexibir um provider, o QuotaDesk atualiza os dados visíveis; se a Turing estiver ativa, a leitura local de atividade do Antigravity continua para animar a sala voxel.

Uma conexão local do Antigravity permite consultar cotas e atividade do servidor loopback do próprio aplicativo; a atividade alimenta a pose do escritório voxel. A descoberta usa processo/porta locais, mantém o token CSRF apenas em memória durante a consulta, não segue redirects e limita a resposta a 4 MiB. Os grupos de modelos podem ser alternados no cartão e a escolha fica salva nas preferências locais, com troca automática para o grupo cujo uso aumentou fora dos 30 minutos após uma escolha manual.

O cartão Figma consulta somente o componente público “Figma Agent” na página de status oficial, no máximo uma vez por hora (ou a cada cinco minutos após falha). Essa consulta revela ao serviço do Figma apenas o acesso usual à página pública; não envia conta, credenciais ou dados de uso. Créditos individuais e execução de tarefas não são expostos por essa API.

Magnific e OpenRouter usam OAuth/MCP iniciado pelo botão Conectar da conexão local. O retorno OAuth escuta apenas `127.0.0.1`, a URL de autorização precisa ser HTTPS e os únicos métodos chamados são `account_balance` e `get-credits`. Tokens OAuth ficam criptografados por DPAPI na linha SQLite da conexão; o saldo Magnific fica em cache por 15 minutos e o OpenRouter por 1 hora. Atualizações de fundo não iniciam login nem chamam modelos.

A tela Turing 3,5 polegadas pode ser ativada em Configurações › Monitores (“Segunda tela”). O Tauri localiza o dispositivo serial CH340 e envia uma composição 320×480 RGB565 com apenas os escritórios voxel dos providers visíveis, em páginas de até três salas. Só há paginação quando mais de três providers estão visíveis. O passo de animação é 125 ms e a composição só é recodificada quando a pose muda (a cada sete passos, cerca de 875 ms); quadros iguais não geram tráfego serial e mudanças pequenas são agrupadas em blocos de 16 px, com quadro completo quando mais de 60% mudou. Uma falha pausa novas tentativas por cinco segundos; o botão de busca tenta imediatamente. As páginas continuam alternando a cada oito segundos. Nas configurações é possível consultar a conexão, procurar a tela novamente e selecionar retrato ou paisagem. A tela não recebe dashboard. A conexão é local e fica desligada por padrão.

## Configurações

As configurações têm seis abas, com uma opção por linha:

- **Geral:** sempre no topo, fixar posição, iniciar com o sistema, exibir menu superior (desligado, o menu aparece ao passar o mouse no topo) e minimizar para a bandeja.
- **Conexões:** liga/desliga e ordem de cada ferramenta, com estado em linguagem simples e o botão **Conectar** quando falta conexão; clima; e **Conexões avançadas** (verificar, reinstalar, editar, remover, chave de API, outra conta e guia para adicionar provedor).
- **Monitores:** resolução (Desktop ou Compacto, F11), segunda tela USB e barra lateral (liga/desliga, monitor e borda).
- **Aparência:** visual do painel (Escritório, Retrô ou Só os cartões), plano de fundo, animações, estilo e fixação da barra lateral, escala (80% a 120%, por zoom nativo do WebView), brilho das bordas e fontes.
- **Avisos:** som, pendências do Claude Code e renovação de cota.
- **Dados:** atualização automática, atualizar agora e última atualização.

## Cartões

O botão "⋯" de cada cartão abre o menu da ferramenta:
- **Ações:** atualizar o consumo, conectar ou trocar conta, como conectar, pendências e próximo grupo ou ferramenta.
- **Nível visual:** só ícone, ícone e estado, ou dados completos.
- **Janelas visíveis:** 5 horas e semanal.
- **Ocultar a ferramenta.**

As escolhas ficam salvas no perfil. As barras mostram um marcador de ritmo: onde o uso estaria se a cota fosse gasta por igual até a renovação. No visual Retrô, cada cartão mostra uma janela grande (as bolinhas alternam entre 5 h e semanal), a outra numa barra fina e a caixa "RENOVA EM".

## Clima (opcional)

Em Configurações › Conexões › Clima, a pessoa busca a cidade pelo nome, em qualquer lugar do planeta, e escolhe na lista (com estado e país, para separar homônimos). Também pode digitar coordenadas (`-23.55, -46.63`), que são salvas sem passar pela busca. Escolher o local liga o clima; o interruptor desliga. A temperatura pode ser em °C ou °F. Com o clima ligado, as janelas do escritório mostram o tempo real: nuvens pela cobertura, garoa, chuva, tempestade com relâmpago, neve e neblina, sobre o céu da hora do dia.

O serviço é gratuito e sem conta: a busca usa a Geocoding API do Open-Meteo, e a previsão usa o Open-Meteo. Se ele responder com sobrecarga, o app tenta de novo uma vez e então usa o MET Norway (`api.met.no`). Os dados de ambos são CC BY 4.0. Só saem do computador o nome digitado na busca e, a cada 30 minutos, as coordenadas arredondadas a duas casas (cerca de 1 km). O pedido ao MET Norway leva um User-Agent com o nome do app e o endereço do repositório, sem dado pessoal.

## Barra lateral

A barra lateral é opcional. Ela fica em qualquer borda de qualquer monitor e tem dois estilos:

- **Minimalista** (padrão): segue o formato do Codenotch (MIT), uma aba preta presa à borda com curvas largas e contorno sutil. Recolhida, é uma faixa fina com duas barrinhas por ferramenta. Ao passar o mouse, abre com um anel duplo por ferramenta (5 h por fora, semanal por dentro), o logo e o percentual. Sobre uma ferramenta, um balão mostra renovação, % usado, folga ou ritmo e a previsão. As cores são as do WinForms: cada ferramenta na própria cor, âmbar a partir de 70% e vermelho a partir de 90%.
- **Expandido:** a lista com barras.

Pelo botão direito sobre a barra, um menu permite mantê-la aberta, abrir o painel, trocar de estilo, centralizar na borda e desligar. Para mudar a barra de lugar, basta arrastá-la: ela encaixa na borda mais próxima do monitor onde for solta e guarda a posição ao longo dessa borda. A janela da barra tem só a permissão de receber eventos do app (`src-tauri/capabilities/dock.json`).

## Dados e privacidade

A aplicação usa o identificador Tauri `com.quotadesk.opensource.dev` e mantém o banco SQLite e as preferências no diretório de dados local do usuário (no Windows, `%LOCALAPPDATA%\com.quotadesk.opensource.dev`). Nenhum dado do QuotaDesk WinForms ou de outra edição é copiado ou importado. Na primeira execução desta versão, os dados da edição Tauri vindos do diretório anterior só são copiados quando o banco confirma o perfil `opensource-dev`; a origem é preservada e uma pasta de destino já existente nunca é sobrescrita. Não há telemetria nem sincronização remota.

Ao ocultar a janela, o app pausa animação e consultas de cota, saldo e estado público. O receptor local de hooks continua ativo para registrar, apenas em memória, transições de sessão do Claude Code. Se a tela Turing estiver ligada, continua atualizando atividade local e quadros voxel; ao reabrir a janela, atualiza os providers imediatamente.

## Executar localmente

A partir desta pasta:

```powershell
npm install
npm run dev
```

### Compilar para macOS

Use Node.js 24, a toolchain Rust estável e as ferramentas de compilação da Apple. O pacote universal exige macOS 14 (Sonoma) ou mais recente e inclui código nativo para Apple Silicon e Intel.

```sh
# Na raiz do repositório
cd apps/desktop
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm ci
npm run build:macos
```

O build grava `QuotaDesk.app` em `src-tauri/target/universal-apple-darwin/release/bundle/macos/` e o instalador em `src-tauri/target/universal-apple-darwin/release/bundle/dmg/`. Abra o DMG, arraste o app para Aplicativos e escolha **Abrir QuotaDesk** no ícone da barra de menus.

Preferências, SQLite e o script de linha de status do Claude ficam em `~/Library/Application Support/com.quotadesk.opensource.dev/`. O app usa o Keychain para guardar as credenciais das conexões. O simulador Turing está disponível, e o controle da tela física por USB e a configuração de início automático no app ainda são exclusivos do Windows.

O workflow [macOS](../../.github/workflows/macos.yml) também gera o DMG e seu SHA-256 como artefato de teste. Para distribuição pública, gere o pacote com uma identidade Developer ID Application e credenciais de notarização disponíveis no ambiente de build. Consulte os nomes de variáveis no [guia de assinatura do Tauri](https://v2.tauri.app/distribute/sign/macos/).

Para executar os testes no Mac:

```sh
npm run prepare:assets
npm run test:ui
cargo test --locked --features native-notifications --manifest-path src-tauri/Cargo.toml
```

### Testes no Windows

Para executar os testes unitários Rust no Windows, use o script que injeta o manifesto Common Controls v6 somente no harness de testes:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\test-windows.ps1
```

Os testes rápidos da interface (dock e animação do Loft) não precisam abrir o app nem acessar contas de providers:

```powershell
npm run test:ui
```

Para compilar um bundle local:

```powershell
npm run build
```

O pacote Windows com a opção de inicialização automática usa:

```powershell
npm run build:windows
```

Esse comando ativa a feature `windows-autostart`. A preferência é gravada somente no Registro do usuário atual; `npm run dev` e o build padrão não expõem nem alteram a inicialização. Os instaladores também têm ações para limpar essa entrada ao desinstalar.

Os bundles Windows incluem o instalador WebView2 offline: a instalação do QuotaDesk não precisa baixar componentes da rede. O WebView2 só é executado pelo instalador se ainda não estiver presente; essa opção deixa os pacotes maiores (aproximadamente 291 MiB para MSI e 293 MiB para NSIS neste build). O runtime oficial é obtido durante a compilação. O NSIS instala no perfil do usuário e não requer elevação; o MSI segue o escopo `perMachine` padrão do Tauri e requer administrador. Em ambos os casos, banco e credenciais permanecem isolados no perfil local de cada usuário.

O script `prepare-assets.mjs` copia para `ui/assets` o manifest, a placa e as poses do repositório; a cópia gerada é ignorada pelo Git. O status detalhado, as lacunas de paridade e as próximas etapas estão em [MIGRATION_STATUS.md](MIGRATION_STATUS.md).

## Provedores, onboarding e consistência de cota

- **Novos provedores somente leitura:** além de Codex, Claude Code, Antigravity, Magnific, OpenRouter e Figma, a versão desktop em Tauri inclui leitores de cota para **Cursor**, **Kimi Code** e **OpenCode Go**, com armazenamento seguro de credenciais por plataforma (`credential_store.rs`: DPAPI no Windows, Keychain no macOS e Secret Service no Linux).
- **Antigravity 2.34+:** passa a ler o arquivo de descoberta local `%USERPROFILE%\.gemini\antigravity\daemon\hub_<porta>.json` validando PID e porta ativa em `127.0.0.1`, mantendo o token apenas em memória (`zeroize`).
- **Onboarding e saída:** tela de boas-vindas na primeira execução para escolher os provedores visíveis e diálogo de saída com opção de iniciar com o Windows.
- **Consistência e frescor de cota:** cada leitura registra `checked_at`, `last_attempt_at` e `source_updated_at`; o botão de atualização exibe anel de progresso, os cartões priorizam janelas de 5 h e semanais, e a tela Turing 3,5" exibe clima + temperatura ao lado do horário e LEDs de frescor da leitura.

## Estado da paridade Windows — 2026-11-26

A janela do Loft está disponível como flyout local com layouts completo/compacto, página de três providers alinhada às salas voxel, largura de 340/600/888 px segundo a quantidade configurada e posicionamento corrigido para usar as dimensões novas após redimensionar. As configurações estão separadas em Geral, Aparência, Avisos, Dados e Ferramentas e mostram a versão/build. Cards preservam dados desconhecidos como `--`; clique/teclado alterna o resumo de quota com a indicação de ritmo apenas quando há reset e duração que permitam estimar.

A validação Windows da UI usou uma identidade de smoke temporária e um banco local independente. O teste final passou 16 casos de UI e 60 casos Rust. Conta de provider real e tela Turing física não foram usadas; consulte [MIGRATION_STATUS.md](MIGRATION_STATUS.md) para os resultados e limites da validação.
