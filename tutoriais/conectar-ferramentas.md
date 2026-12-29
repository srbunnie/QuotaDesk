# Conectar cada ferramenta

**Português** · [English](../tutorials/connect-tools.md)

O QuotaDesk lê o que cada ferramenta já guarda ou informa no seu computador. Ele nunca lê o login do Claude Code nem o do Codex. Se você já está logado nelas, quase tudo aparece sozinho.

| Ferramenta | O que você faz | Tempo |
|---|---|---|
| [Codex](#codex) | Ter o Codex instalado e logado | — |
| [Claude Code](#claude-code) | Ter o Claude Code instalado e logado | — |
| [Antigravity](#antigravity) | Ter a CLI oficial instalada e logada, no Windows | — |
| [OpenRouter](#openrouter) | Clicar em **Conectar** e fazer login no navegador | 1 min |
| [Anthropic API](#anthropic-api) | Colar uma chave Admin (opcional) | 2 min |
| [Figma](#figma) | Nada | — |

Magnific, Cursor, Kimi Code e OpenCode Go estão pausados. Se você tem uma conta antiga de um deles, clique em **Remover** na linha dela.

Onde ficam as ações citadas abaixo:

- **Configurações:** a engrenagem no topo do painel, ou o botão direito no ícone perto do relógio.
- **Contas:** a primeira aba das configurações. Cada linha mostra o estado da leitura e uma ação principal. O resto fica em **Mais opções**.
- **Menu do cartão:** o botão `⋯` no canto de cada cartão do painel.

Para esconder uma ferramenta que você não usa, desligue o interruptor dela em **Configurações › Cartões**.

---

## Codex

**Mostra:** cotas de 5 horas e semanal do seu plano do ChatGPT, e se o Codex está trabalhando.

1. Instale o Codex: o CLI (`npm i -g @openai/codex`) ou o app desktop.
2. Faça login com a sua conta do ChatGPT (`codex login` no terminal, ou pelo app).
3. Abra o QuotaDesk. O cartão do Codex aparece sozinho.

**De onde vem:** o QuotaDesk inicia `codex app-server` em segundo plano e pede só os limites da conta. A atividade vem dos tipos de evento nos logs de sessão em `%USERPROFILE%\.codex\sessions`. O conteúdo das mensagens não é lido, e nada é enviado ao modelo.

**Se não aparecer:**

| Mensagem no cartão | O que fazer |
|---|---|
| *Codex CLI não encontrado* | O QuotaDesk procura `codex.exe` no `PATH` e em `%LOCALAPPDATA%\OpenAI\Codex\bin`. Se estiver em outro lugar, crie a variável de ambiente `AI_MONITOR_CODEX_EXE` com o caminho completo do `codex.exe` e reabra o QuotaDesk. |
| *Nenhuma janela de cota disponível* | Com login por chave de API não há cota de 5 horas ou semanal para mostrar. Entre com a conta do ChatGPT. |
| *Não foi possível ler os limites do Codex* | Rode `codex` uma vez no terminal para conferir se o login está válido. Depois, use **Atualizar consumo** no menu do cartão. |

Mais detalhes em [Conectar o Codex](../docs/docs/md/connect-codex.md).

---

## Claude Code

**Mostra:** cotas de 5 horas e semanal, com o horário de renovação.

1. Instale o Claude Code 2.1.273 ou mais novo pelo [instalador oficial](https://code.claude.com/docs/en/setup) e entre com a sua conta.
2. No QuotaDesk, abra **Configurações › Contas**. Se o Claude não estiver na lista, clique em **+ Adicionar conta** e escolha **Assinatura Claude**.
3. Clique em **Verificar agora**.

**De onde vem:** a cada 5 minutos, o QuotaDesk roda o comando oficial `/usage` do Claude Code, em modo seguro. Não precisa de terminal aberto, não chama modelos e não gasta cota. Se a consulta falhar, valem, nesta ordem, o cache do T3 Code, a linha de status e o histórico do app Claude.

**Estado ao vivo (opcional):** com os hooks, o personagem trabalha quando o Claude trabalha, e o Windows avisa quando ele espera por você. Copie o bloco `hooks` do [modelo](../apps/desktop/claude-code-hooks.template.json) para o `settings.json` do Claude Code, sem apagar os hooks que você já tem, e abra uma sessão nova.

**Se não aparecer:**

| O que aparece | O que fazer |
|---|---|
| *Claude Code não encontrado neste computador* | Instale pelo instalador oficial. O QuotaDesk procura o `claude.exe` em `%USERPROFILE%\.local\bin` e no `PATH`. |
| *Esta versão do Claude Code não informa a cota* | Atualize para a 2.1.273 ou mais nova e clique em **Verificar agora**. |
| *Consulta do Claude suspensa até reiniciar* | O Claude Code informou consumo durante a consulta. Feche e abra o QuotaDesk. |
| *Porta local 32871 ocupada* | Outro programa, ou outra cópia do QuotaDesk, usa a porta dos hooks. Feche-o e reabra o QuotaDesk. |

**Privacidade:** o QuotaDesk não lê o login, as conversas nem os projetos do Claude. Dos hooks, usa só o id da sessão, o nome da ferramenta, o tipo de aviso e o nome da pasta, e apenas na memória.

As fontes de apoio e o passo a passo da linha de status estão em [Conectar o Claude Code](../docs/docs/md/connect-claude.md).

---

## Antigravity

**Mostra:** a cota de cada grupo de modelos, como Gemini e Claude.

1. Entre na CLI do Antigravity e confira se `agy usage --json` retorna os limites.
2. No QuotaDesk, abra **Configurações › Contas**. Se o Antigravity não estiver na lista, clique em **+ Adicionar conta**. Depois, clique em **Verificar agora**.

**De onde vem:** só da CLI oficial, com o login que você já tem. O QuotaDesk procura `agy.exe` em `%LOCALAPPDATA%\agy\bin`, a pasta do instalador oficial, e depois em `%USERPROFILE%\.gemini\bin`, das versões antigas.

---

## OpenRouter

**Mostra:** saldo em US$, gasto por dia e previsão de quando o saldo acaba.

1. Abra **Configurações › Contas**. Se o OpenRouter não estiver na lista, clique em **+ Adicionar conta**. Depois, clique em **Conectar**.
2. Entre na OpenRouter no navegador e autorize.
3. Volte ao QuotaDesk.

**De onde vem:** o MCP oficial da OpenRouter (`mcp.openrouter.ai/mcp`). O login fica no banco local, protegido pelo Windows. A chave criada tem limite de US$ 0, de propósito: ela só serve para ler o saldo.

**O login vale 7 dias.** A OpenRouter não o renova sozinha. Quando a conta mostrar *Login vencido*, clique em **Reconectar**.

**Se não aparecer:** em falha de rede, o QuotaDesk tenta de novo sozinho e mantém a última leitura, marcada como desatualizada. Em conta de organização, confira as permissões do seu workspace na OpenRouter.

---

## Anthropic API

**Mostra:** o gasto da sua organização nos últimos 30 dias, em US$. É opcional e fica separado da assinatura do Claude: as duas podem ficar ligadas.

1. Em **Configurações › Contas**, clique em **+ Adicionar conta** e escolha **Anthropic API**.
2. Cole uma chave Admin da sua organização. Ela fica protegida pelo Windows.

**De onde vem:** da API oficial de administração. O QuotaDesk envia só a chave e o intervalo de datas a `api.anthropic.com`. O valor inclui todos os apps e pessoas da organização, não só o Claude Code. Sem uma chave de organização, deixe esta conta de fora.

---

## Figma

**Mostra:** se o serviço **Figma Agent** está operacional, degradado ou fora do ar.

Não há nada a configurar. O QuotaDesk lê a página pública `status.figma.com` uma vez por hora. É o status global do serviço: não verifica os créditos nem as tarefas da sua conta.

---

## O que cada conta informa

| Conta | O que informa | O que não informa |
|---|---|---|
| Codex | Limites do plano e resets extras | Tokens e custo |
| Assinatura Claude | Limites do plano | Tokens, custo ou preço da assinatura |
| Anthropic API | Custo da organização em US$ (30 dias) | Limites do plano Pro ou Max |
| Antigravity | Limites por grupo de modelos | Tokens e custo |
| OpenRouter | Saldo de créditos e ritmo de gasto | Custo por modelo |
| Figma | Estado do serviço | Uso ou limites da sua conta |

O QuotaDesk não estima custo por tabela de preços. Quando a fonte não informa um valor, ele fica vazio, o que não quer dizer zero.

## Deixar seus agentes verem as cotas

Claude Code, Codex e T3 Code podem consultar quanto resta em cada conta antes de começar uma tarefa. Ligue **Permitir consulta** em **Configurações › Contas** e siga [Cotas para agentes](../docs/docs/md/agent-quotas.md).

## Onde ficam os dados e como desconectar tudo

Tudo fica em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**. Para desconectar uma conta, use **Mais opções › Remover conta** na linha dela. Para revogar também do lado do serviço, remova a autorização no site da ferramenta. Para apagar tudo, feche o QuotaDesk e apague a pasta acima.

Nunca anexe esses arquivos em issues: veja o [SECURITY.md](../SECURITY.md).

Falta uma ferramenta? Veja [como adicionar uma nova](../AGENTS.md#tutorial-legado-adicionar-uma-ferramenta-no-winforms).
