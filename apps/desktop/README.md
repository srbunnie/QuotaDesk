# Migração Tauri — QuotaDesk Windows primeiro

Esta pasta é a base da migração total do QuotaDesk para Tauri. A entrega começa no Windows; Linux e macOS entram depois de estabilizada a paridade necessária no Windows. O app atual continua como referência até que os fluxos equivalentes estejam migrados e validados.

A janela flutuante usa a placa e os sprites reais do Loft. Ela abre perto da bandeja, pode ser movida, fixada, compactada ou ocultada. A navegação percorre as seis salas em dois grupos de três. As configurações podem ser abertas pelo ícone na janela ou pelo menu da bandeja. O adaptador de atividade do Codex lê apenas marcadores dos logs locais recentes e não guarda o conteúdo das sessões. A cota do Codex é consultada pelo `codex app-server` local, limitada a uma tentativa por minuto e exibida no cartão do provider.

O cadastro de conexões também já usa o armazenamento local: métodos de cobrança são conexões distintas, para permitir assinatura e API simultâneas. Uma conexão Claude por assinatura habilitada permite ler as amostras locais de uso publicadas pelo app Claude; os percentuais ficam apenas em memória, com até 45 segundos de cache e sem inferir horário de renovação. O botão **Verificar** consulta localmente Codex, Claude por assinatura e Antigravity. No Windows, credenciais Anthropic são protegidas com DPAPI; o teste dessa API só ocorre quando acionado pelo usuário.

O estado em tempo real do Claude Code usa hooks HTTP locais em `127.0.0.1:32871`. Para ativá-los, mescle o objeto `hooks` de [claude-code-hooks.template.json](claude-code-hooks.template.json) no `~/.claude/settings.json` (no Windows, `%USERPROFILE%\.claude\settings.json`), preservando as demais configurações e hooks já existentes; reinicie o Claude Code depois. O Tauri guarda em memória apenas o estado resumido, o nome curto do projeto e o tipo de espera. Prompts, caminhos completos e argumentos de ferramentas são descartados. Se a edição do QuotaDesk WinForms estiver aberta ao mesmo tempo, ela pode ocupar a mesma porta; use apenas uma edição enquanto valida os hooks.

Nas configurações, **Avisos** controla as notificações locais quando uma sessão do Claude Code passa a aguardar permissão ou resposta. A opção começa ligada e fica salva nas preferências locais. Cada transição para espera gera no máximo um aviso. No Windows, as notificações do sistema só aparecem na versão instalada; `npm run dev` não é suficiente para validá-las. A segunda opção acompanha as renovações das cotas semanais e de cinco horas do Codex e Claude; usa o horário de reset conhecido ou uma queda clara no percentual, e ignora o Antigravity para não tratar a troca de grupo como renovação. O botão **Aguardando** abre a lista em memória das sessões Claude Code pendentes, permite dispensar uma sessão ou todas e mostra apenas nome curto do projeto, tipo e horário aproximado; não expõe IDs, prompts nem caminhos.

O intervalo de consulta dos providers pode ser ajustado localmente para 15, 30 ou 60 segundos, reduzindo as leituras periódicas. A preferência fica no arquivo local de configurações; a cadência de oito segundos da tela Turing e os caches próprios de cada provider não mudam.

Também é possível solicitar uma atualização imediatamente pelo botão ↻ na janela ou com F5, como no WinForms. A ação relê Codex, Claude e Antigravity nas fontes locais. Magnific, OpenRouter e o status público do Figma mantêm seus caches próprios para evitar consultas remotas repetidas.

Providers ocultos nas configurações não iniciam consultas periódicas de cota/status remoto. Ao reexibir um provider, o QuotaDesk atualiza os dados visíveis; se a Turing estiver ativa, a leitura local de atividade do Antigravity continua para animar a sala voxel.

Uma conexão local do Antigravity permite consultar cotas e atividade do servidor loopback do próprio aplicativo; a atividade alimenta a pose do escritório voxel. A descoberta usa processo/porta locais, mantém o token CSRF apenas em memória durante a consulta, não segue redirects e limita a resposta a 4 MiB. Os grupos de modelos podem ser alternados no cartão e a escolha fica salva nas preferências locais, com troca automática para o grupo cujo uso aumentou fora dos 30 minutos após uma escolha manual.

O cartão Figma consulta somente o componente público “Figma Agent” na página de status oficial, no máximo uma vez por hora (ou a cada cinco minutos após falha). Essa consulta revela ao serviço do Figma apenas o acesso usual à página pública; não envia conta, credenciais ou dados de uso. Créditos individuais e execução de tarefas não são expostos por essa API.

Magnific e OpenRouter usam OAuth/MCP iniciado pelo botão Conectar da conexão local. O retorno OAuth escuta apenas `127.0.0.1`, a URL de autorização precisa ser HTTPS e os únicos métodos chamados são `account_balance` e `get-credits`. Tokens OAuth ficam criptografados por DPAPI na linha SQLite da conexão; o saldo Magnific fica em cache por 15 minutos e o OpenRouter por 1 hora. Atualizações de fundo não iniciam login nem chamam modelos.

A tela Turing 3,5 polegadas pode ser ativada no cabeçalho. O Tauri localiza o dispositivo serial CH340 e envia uma composição 320×480 RGB565 com apenas os escritórios voxel dos providers visíveis, em páginas de até três salas. Só há paginação quando mais de três providers estão visíveis. O passo de animação é 125 ms e a composição só é recodificada quando a pose muda (a cada sete passos, cerca de 875 ms); quadros iguais não geram tráfego serial e mudanças pequenas são agrupadas em blocos de 16 px, com quadro completo quando mais de 60% mudou. Uma falha pausa novas tentativas por cinco segundos; o botão de busca tenta imediatamente. As páginas continuam alternando a cada oito segundos. Nas configurações é possível consultar a conexão, procurar a tela novamente e selecionar retrato ou paisagem. A tela não recebe dashboard. A conexão é local e fica desligada por padrão.

## Dados e privacidade

A aplicação usa o identificador Tauri `com.quotadesk.opensource.dev` e mantém o banco SQLite e as preferências no diretório de dados local do usuário (no Windows, `%LOCALAPPDATA%\com.quotadesk.opensource.dev`). Nenhum dado do QuotaDesk WinForms ou de outra edição é copiado ou importado. Na primeira execução desta versão, os dados da edição Tauri vindos do diretório anterior só são copiados quando o banco confirma o perfil `opensource-dev`; a origem é preservada e uma pasta de destino já existente nunca é sobrescrita. Não há telemetria nem sincronização remota.

Ao ocultar a janela, o app pausa animação e consultas de cota, saldo e estado público. O receptor local de hooks continua ativo para registrar, apenas em memória, transições de sessão do Claude Code. Se a tela Turing estiver ligada, continua atualizando atividade local e quadros voxel; ao reabrir a janela, atualiza os providers imediatamente.

## Executar localmente

A partir desta pasta:

```powershell
npm install
npm run dev
```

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

## Estado da paridade Windows — 2026-11-26

A janela do Loft está disponível como flyout local com layouts completo/compacto, página de três providers alinhada às salas voxel, largura de 340/600/888 px segundo a quantidade configurada e posicionamento corrigido para usar as dimensões novas após redimensionar. As configurações estão separadas em Geral, Aparência, Avisos, Dados e Ferramentas e mostram a versão/build. Cards preservam dados desconhecidos como `--`; clique/teclado alterna o resumo de quota com a indicação de ritmo apenas quando há reset e duração que permitam estimar.

A validação Windows da UI usou uma identidade de smoke temporária e um banco local independente. O teste final passou 16 casos de UI e 60 casos Rust. Conta de provider real e tela Turing física não foram usadas; consulte [MIGRATION_STATUS.md](MIGRATION_STATUS.md) para os resultados e limites da validação.
