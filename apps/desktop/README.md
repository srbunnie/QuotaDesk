# QuotaDesk desktop (Tauri)

Esta pasta contém a versão Tauri do QuotaDesk. O Windows tem instaladores publicados. O macOS tem um pacote de prévia para compilação local, e o Linux está no roteiro.

A janela flutuante usa a placa e os sprites reais do Loft. Ela abre perto da bandeja, pode ser movida, fixada, compactada ou ocultada. A navegação percorre as seis salas em dois grupos de três. O cabeçalho mostra sempre os botões de avisos, som, fixar posição, sempre no topo, atualizar (F5), compactar (F11), minimizar para a bandeja, configurações (engrenagem) e sair. As configurações também abrem pelo menu da bandeja. O adaptador de atividade do Codex lê apenas marcadores dos logs locais recentes e não guarda o conteúdo das sessões. A cota do Codex é consultada pelo `codex app-server` local, limitada a uma tentativa por minuto e exibida no cartão do provider.

O cadastro de conexões também já usa o armazenamento local: métodos de cobrança são conexões distintas, para permitir assinatura e API simultâneas.

A cota do Claude por assinatura vem do comando oficial `/usage` do Claude Code 2.1.273 ou mais novo, em modo seguro, a cada 5 minutos (1 depois de uma falha). A consulta não precisa de terminal, não chama modelos e não gasta cota. Se o CLI informar qualquer consumo, ela fica suspensa até o app reabrir. Três fontes locais servem de apoio, nesta ordem:

1. **Cache do T3 Code (opcional):** só a seção de limites do perfil padrão, quando **Usar cota do T3 Code** está ligado.
2. **Linha de status do Claude Code:** depois de cada resposta numa sessão no terminal, o Claude Code passa ao script `claude-statusline.ps1` os limites da conta, com percentual e horário de renovação de 5 h e da semana. O script grava só esses números, com o horário em que rodou, em `claude-limits.json` na pasta do perfil. Uma sessão parada pode repetir um número antigo. Não lê credenciais e não envia nada. O app mantém uma cópia do script na pasta do perfil (`%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1`). Para ativar, use **Configurar linha de status** em **Contas › Mais opções**, ou acrescente ao `~/.claude/settings.json`:

   ```json
   "statusLine": { "type": "command", "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<seu-usuario>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\"" }
   ```

   Troque `<seu-usuario>` pelo seu usuário do Windows; o JSON não expande `%LOCALAPPDATA%`. No macOS, o app mantém `claude-statusline.sh` (lê o JSON com o `plutil` do sistema) e a chave fica:

   ```json
   "statusLine": { "type": "command", "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\"" }
   ```

   A leitura vale como atual por 30 minutos.
3. **Histórico do app Claude de desktop:** amostras a cada ~15 minutos, gravadas só enquanto o app está aberto, sem horário de renovação.

Vale a consulta oficial e, se ela passar de 10 minutos, a primeira da lista com uma leitura mais nova que isso. Sem leitura recente, o cartão pode mostrar a última leitura local disponível. Uma fonte nunca completa outra. Só a consulta oficial e o cache do T3 Code vão para os agentes. Uma janela já renovada é descartada até a próxima leitura. Os percentuais das fontes locais ficam só em memória, com cache de 45 segundos. **Verificar agora** consulta a conta na hora. No Windows, credenciais Anthropic são protegidas com DPAPI; o teste dessa API só ocorre quando acionado pelo usuário.

O estado em tempo real do Claude Code usa hooks HTTP locais em `127.0.0.1:32871`. Para ativá-los, mescle o objeto `hooks` de [claude-code-hooks.template.json](claude-code-hooks.template.json) no `~/.claude/settings.json` (no Windows, `%USERPROFILE%\.claude\settings.json`), preservando as demais configurações e hooks já existentes; reinicie o Claude Code depois. O Tauri guarda em memória apenas o estado resumido, o nome curto do projeto e o tipo de espera. Prompts, caminhos completos e argumentos de ferramentas são descartados. Se a edição do QuotaDesk WinForms estiver aberta ao mesmo tempo, ela pode ocupar a mesma porta; use apenas uma edição enquanto valida os hooks.

Nas configurações, **Avisos** controla as notificações locais quando uma sessão do Claude Code passa a aguardar permissão ou resposta. A opção começa ligada e fica salva nas preferências locais. Cada transição para espera gera no máximo um aviso. No Windows, as notificações do sistema só aparecem na versão instalada; `npm run dev` não é suficiente para validá-las. A segunda opção acompanha as renovações das cotas semanais e de cinco horas do Codex e Claude; usa o horário de reset conhecido ou uma queda clara no percentual, e ignora o Antigravity para não tratar a troca de grupo como renovação. O botão **Aguardando** abre a lista em memória das sessões Claude Code pendentes, permite dispensar uma sessão ou todas e mostra apenas nome curto do projeto, tipo e horário aproximado; não expõe IDs, prompts nem caminhos.

O intervalo de consulta dos providers pode ser ajustado localmente para 15, 30 ou 60 segundos, reduzindo as leituras periódicas. A preferência fica no arquivo local de configurações; a cadência de oito segundos da tela Turing e os caches próprios de cada provider não mudam.

Com o painel oculto, o app continua lendo as assinaturas exibidas no painel, para alimentar a bandeja, o histórico e os avisos de renovação. Com **Permitir consulta** ligado, todas as contas ativas são lidas em um ritmo próprio, com o painel aberto ou não, mesmo as de cartões escondidos.

Também é possível solicitar uma atualização imediatamente pelo botão ↻ na janela ou com F5, como no WinForms. A ação relê Codex, Claude e Antigravity nas fontes locais. O OpenRouter e o status público do Figma mantêm seus caches próprios para evitar consultas remotas repetidas.

A consulta periódica de cotas inclui os provedores do painel visível e os selecionados em uma saída Turing ativa. Ao reexibir o painel, o QuotaDesk atualiza os dados visíveis. Os caches dos provedores continuam limitando a frequência de consulta das fontes.

No Windows, o QuotaDesk lê as cotas do Antigravity com o comando oficial `agy usage --json`. O cartão mostra os grupos e janelas quando a CLI retorna uma leitura. Os grupos de modelos podem ser alternados no cartão e a escolha fica salva nas preferências locais, com troca automática para o grupo cujo uso aumentou fora dos 30 minutos após uma escolha manual.

O cartão Figma consulta somente o componente público “Figma Agent” na página de status oficial, no máximo uma vez por hora (ou a cada cinco minutos após falha). Essa consulta revela ao serviço do Figma apenas o acesso usual à página pública; não envia conta, credenciais ou dados de uso. Créditos individuais e execução de tarefas não são expostos por essa API.

O OpenRouter usa OAuth no navegador e consulta somente saldo pelo MCP oficial. Magnific, Cursor, Kimi Code e OpenCode Go estão pausados.

A tela Turing 3,5 polegadas pode ser ativada em Configurações › Tela USB. O Tauri localiza o dispositivo serial CH340 e envia uma composição 320×480 RGB565 com apenas os escritórios voxel dos providers visíveis, em páginas de até três salas. Só há paginação quando mais de três providers estão visíveis. O passo de animação é 125 ms e a composição só é recodificada quando a pose muda (a cada sete passos, cerca de 875 ms); quadros iguais não geram tráfego serial e mudanças pequenas são agrupadas em blocos de 16 px, com quadro completo quando mais de 60% mudou. Uma falha pausa novas tentativas por cinco segundos; o botão de busca tenta imediatamente. As páginas continuam alternando a cada oito segundos. Nas configurações é possível consultar a conexão, procurar a tela novamente e selecionar retrato ou paisagem. A tela não recebe dashboard. A conexão é local e fica desligada por padrão.

## Configurações

Na primeira abertura, um assistente de três passos mostra quais ferramentas existem no computador, lê a cota de cada uma escolhida e oferece a inicialização com o Windows. Fechar no X equivale a **Configurar depois**. Para abri-lo de novo, use **Configurações › Contas › Refazer a configuração inicial**.

As configurações têm sete seções.

- **Contas** reúne tudo sobre as contas: estado, última leitura válida e uma ação principal por conta. O resto fica em **Mais opções**. **Verificar agora** consulta a conta e atualiza o cartão. O intervalo de consulta, os horários de leitura e as [cotas para agentes](../../docs/docs/md/agent-quotas.md) também ficam aqui. Novas conexões de Cursor, Kimi, OpenCode Go e Magnific estão desativadas; as antigas podem ser removidas.
- **Cartões** controla quais ferramentas aparecem e em que ordem, por arraste ou pelas setas no controle de ordem. Também controla a exibição das janelas de cinco horas, semanais, créditos e custo de API.
- **Janela** reúne o comportamento da janela, a inicialização com o Windows, o tamanho do painel e a barra lateral.
- **Tela USB** reúne a conexão da Turing, a prévia, a orientação, a página, a escala e os provedores exibidos.
- **Aparência** controla o escritório, as animações, a escala e a tipografia.
- **Avisos** controla som, pendências do Claude Code e renovação de cota.
- **Sobre** mostra a versão, o canal e o commit quando informados durante a compilação. **Copiar diagnóstico** gera um resumo técnico sem dados da conta; nada é enviado. **Verificar atualização** compara a versão instalada com a última release estável publicada.

## Cartões

O botão "⋯" abre o menu da ferramenta. Use as setas para navegar, Enter para acionar e Escape para devolver o foco ao botão.
- **Ações:** atualizar o consumo, conectar ou trocar conta, como conectar, pendências e próximo grupo ou ferramenta.
- **Nível visual:** só ícone, ícone e estado, ou dados completos.
- **Janelas visíveis:** 5 horas e semanal.
- **Ocultar a ferramenta.**

O **Histórico de uso** de um cartão oferece um gráfico e a opção **Amostras em tabela**, com horários e valores paginados.

As escolhas ficam salvas no perfil. As barras mostram um marcador de ritmo: onde o uso estaria se a cota fosse gasta por igual até a renovação. No visual Retrô, cada cartão mostra uma janela grande (as bolinhas alternam entre 5 h e semanal), a outra numa barra fina e a caixa "RENOVA EM".

## Clima

A previsão online está pausada. A cena continua usando a hora local. Local e unidade continuam guardados no perfil.

## Barra lateral

A barra lateral é opcional. Ela fica em qualquer borda de qualquer monitor e tem dois estilos:

- **Minimalista** (padrão): segue o formato do Codenotch (MIT), uma aba preta presa à borda com curvas largas e contorno sutil. Recolhida, é uma faixa fina com duas barrinhas por ferramenta. Ao passar o mouse, abre com um anel duplo por ferramenta (5 h por fora, semanal por dentro), o logo e o percentual. Sobre uma ferramenta, um balão mostra renovação, % usado, folga ou ritmo e a previsão. As cores são as do WinForms: cada ferramenta na própria cor, âmbar a partir de 70% e vermelho a partir de 90%.
- **Expandido:** a lista com barras.

Pelo botão direito sobre a barra, um menu permite mantê-la aberta, abrir o painel, trocar de estilo, centralizar na borda e desligar. Para mudar a barra de lugar, basta arrastá-la: ela encaixa na borda mais próxima do monitor onde for solta e guarda a posição ao longo dessa borda. A janela da barra tem só a permissão de receber eventos do app (`src-tauri/capabilities/dock.json`).

## Dados e privacidade

A aplicação usa o identificador Tauri `com.quotadesk.opensource.dev` e mantém o banco SQLite e as preferências no diretório de dados local do usuário (no Windows, `%LOCALAPPDATA%\com.quotadesk.opensource.dev`). Nenhum dado do QuotaDesk WinForms ou de outra edição é copiado ou importado. Na primeira execução desta versão, os dados da edição Tauri vindos do diretório anterior só são copiados quando o banco confirma o perfil `opensource-dev`; a origem é preservada e uma pasta de destino já existente nunca é sobrescrita. Não há telemetria nem sincronização remota.

Ao ocultar a janela, o app pausa a animação do painel e as consultas frequentes. Uma coleta mais espaçada mantém o ícone da bandeja e o histórico em dia: Codex e Claude a cada 2 minutos, Antigravity e OpenRouter a cada 5. Com **Permitir consulta** ligado, as contas que os agentes veem seguem um ritmo próprio, em [Cotas do QuotaDesk para agentes](quota-reader/README.md), e os agentes podem pedir uma leitura antes da hora. A Turing ativa segue recebendo atividade, cotas dos provedores selecionados e quadros. O receptor local de hooks mantém em memória as transições de sessão do Claude Code. Ao reabrir a janela, o app atualiza os provedores do painel.

## Validação das mudanças no desktop

Execute `npm run test:ui` e `scripts/test-windows.ps1` a partir de `apps/desktop`. O comando `npm run test:ui:windows` usa Edge local e respostas simuladas para verificar abas, nomes acessíveis, retorno de foco no menu e paginação do histórico. Para indicar outro executável Edge, defina `QDESK_EDGE_PATH`.

O empacotador do Windows preenche o commit pelo Git e usa o canal `local`, ou `local-modificada` se houver mudanças sem commit. Para publicar, defina `QDESK_CHANNEL` (por exemplo, `stable` ou `beta`). Em outros builds, forneça também `GIT_COMMIT` ou `GITHUB_SHA`; sem eles, o campo aparece como indisponível.

Os contratos de consulta pela CLI e pelo MCP estão no [README do leitor](quota-reader/README.md).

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

Para gerar os pacotes de distribuição (ZIP portátil, NSIS e MSI), use `npm run package:windows`. Ele compila também o `quotadesk-cli.exe` e o inclui nos três, ao lado do `QuotaDesk.exe`.

`build:windows` ativa a feature `windows-autostart`. A preferência é gravada somente no Registro do usuário atual; `npm run dev` e o build padrão não expõem nem alteram a inicialização. Os instaladores também têm ações para limpar essa entrada ao desinstalar.

Os bundles Windows incluem o instalador WebView2 offline: a instalação do QuotaDesk não precisa baixar componentes da rede. O WebView2 só é executado pelo instalador se ainda não estiver presente; essa opção deixa os pacotes maiores (aproximadamente 291 MiB para MSI e 293 MiB para NSIS neste build). O runtime oficial é obtido durante a compilação. O NSIS instala no perfil do usuário e não requer elevação; o MSI segue o escopo `perMachine` padrão do Tauri e requer administrador. Em ambos os casos, banco e credenciais permanecem isolados no perfil local de cada usuário.

O script `prepare-assets.mjs` copia para `ui/assets` o manifest, a placa e as poses do repositório; a cópia gerada é ignorada pelo Git. O status detalhado, as lacunas de paridade e as próximas etapas estão em [MIGRATION_STATUS.md](MIGRATION_STATUS.md).

## Provedores, onboarding e consistência de cota

- **Onboarding e saída:** tela de boas-vindas na primeira execução para escolher os provedores visíveis e diálogo de saída com opção de iniciar com o Windows.
- **Consistência e frescor de cota:** cada leitura registra `checked_at`, `last_attempt_at` e `source_updated_at`; o botão de atualização exibe anel de progresso, os cartões priorizam janelas de 5 h e semanais, e a tela Turing 3,5 polegadas exibe horário e indicadores de frescor da leitura.

## Estado da paridade Windows — 2026-11-26

A janela do Loft está disponível como flyout local com layouts completo/compacto, página de três providers alinhada às salas voxel, largura de 340/600/888 px segundo a quantidade configurada e posicionamento corrigido para usar as dimensões novas após redimensionar. As opções de atualização do painel ficam em Contas. A versão e a compilação aparecem em Sobre. Cards preservam dados desconhecidos como `--`; clique/teclado alterna o resumo de quota com a indicação de ritmo apenas quando há reset e duração que permitam estimar.

A validação Windows da UI usou uma identidade de smoke temporária e um banco local independente. O teste final passou 16 casos de UI e 60 casos Rust. Conta de provider real e tela Turing física não foram usadas; consulte [MIGRATION_STATUS.md](MIGRATION_STATUS.md) para os resultados e limites da validação.
