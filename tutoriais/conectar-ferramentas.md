# Conectar cada ferramenta

**Português** · [English](../tutorials/connect-tools.md)

O QuotaDesk lê o que cada ferramenta já guarda ou expõe na sua máquina. Ele nunca lê credenciais existentes do Claude Code ou do Codex. A conexão opcional Anthropic API pede uma chave Admin/Analytics separada, digitada por você e protegida localmente com DPAPI. Codex, Antigravity e Figma funcionam sem configuração; Claude Code precisa de uma configuração única; Magnific e OpenRouter usam login no navegador.

| Ferramenta | O que você faz | Tempo |
|---|---|---|
| [Codex](#codex) | Ter o Codex instalado e logado | — |
| [Claude Code](#claude-code) | Colar um trecho no `settings.json` do Claude Code | 5 min |
| [Antigravity](#antigravity) | Deixar o Antigravity aberto | — |
| [Magnific](#magnific) | **Conectar Magnific** e fazer login no navegador | 1 min |
| [OpenRouter](#openrouter) | **Conectar OpenRouter** e fazer login no navegador | 1 min |
| [Figma](#figma) | Nada | — |

Para esconder uma ferramenta que você não usa: **Configurações › Conexões**, desmarque o interruptor dela (ou **Ocultar ferramenta** no menu `⋯`).

Onde ficam as ações citadas abaixo:

- **Menu da bandeja:** clique com o botão direito no ícone do QuotaDesk perto do relógio.
- **Conexões / Boas-vindas:** **Configurações › Conexões › + Adicionar** ou **Gerenciar** (e a tela de boas-vindas ao configurar um perfil novo).
- **Menu do card:** o botão `⋯` no canto de cada card do painel.
- **Configurações:** o ícone de engrenagem no topo do painel (6 abas: Geral, Conexões, Monitores, Aparência, Avisos e Dados).

---

## Codex

**Mostra:** cotas de 5 horas e semanal do seu plano do ChatGPT, e se o Codex está trabalhando.

1. Instale o Codex: o CLI (`npm i -g @openai/codex`) ou o app desktop.
2. Faça login com a sua conta do ChatGPT (`codex login` no terminal, ou pelo app).
3. Abra o QuotaDesk. O card do Codex aparece sozinho.

**De onde vem:** o QuotaDesk inicia `codex app-server` em segundo plano e pede só os limites da conta. A atividade vem dos tipos de evento nos logs de sessão em `%USERPROFILE%\.codex\sessions` (comando, edição, raciocínio), e o título que aparece no balão do personagem é o nome da conversa no índice do próprio Codex. O conteúdo das mensagens não é lido, e nada é enviado ao modelo.

**Se não aparecer:**

| Mensagem no card | O que fazer |
|---|---|
| *Codex CLI não encontrado.* | O QuotaDesk procura `codex.exe` no `PATH` e em `%LOCALAPPDATA%\OpenAI\Codex\bin`. Se estiver em outro lugar, crie a variável de ambiente `AI_MONITOR_CODEX_EXE` com o caminho completo do `codex.exe` e reabra o QuotaDesk. |
| *Nenhuma janela de cota disponível.* | Com login por chave de API não há cota de 5 horas ou semanal para mostrar. Entre com a conta do ChatGPT. |
| *Não foi possível ler os limites do Codex.* | Rode `codex` uma vez no terminal para conferir se o login está válido, depois **Atualizar consumo** no menu do card. |

---

## Claude Code

**Mostra:** cotas de 5 horas e semanal (exatas), o estado em tempo real de cada sessão e os pedidos de permissão ou perguntas esperando por você.

O Claude Code tem três fontes, da mais para a menos precisa:

1. **statusLine do Claude Code no terminal:** porcentagens e horários de renovação exatos.
2. **Histórico do app Claude (desktop):** amostras a cada ~15 min. O QuotaDesk usa sozinho quando não há statusLine e marca os valores com `~` (estimado). O arquivo é o `plan-usage-history.json` do app Claude: em `%APPDATA%\Claude\` no Windows e em `~/Library/Application Support/Claude/` no macOS. O app Claude só grava amostras enquanto está aberto.
3. **Hooks:** dizem em tempo real se a sessão está trabalhando, esperando você ou parada.

O passo a passo abaixo liga a 1 e a 3.

### Opção avançada: API oficial de uso (ainda não implementada)

Há uma quarta forma de obter a cota exata sem depender do terminal nem do app: consultar `GET https://api.anthropic.com/api/oauth/usage` com o token que o Claude Code guarda em `%USERPROFILE%\.claude\.credentials.json`. É o método de outros monitores, como o Codenotch, e devolve as porcentagens e os horários de renovação das janelas de 5 horas e semanal, a cada ~5 min.

> **⚠️ Aviso:** esta opção **lê uma credencial** de outra ferramenta e a envia à Anthropic. Por isso ela contraria a regra atual do QuotaDesk de não ler credenciais, e **não está disponível** nas versões atuais. Se for adicionada, será desligada por padrão e só ativada por você.
>
> - O token ficaria apenas na memória do QuotaDesk: não seria gravado, copiado nem registrado.
> - Um token vencido não seria enviado. Quem renova o arquivo é o Claude Code de terminal; o Claude Code do app desktop não o atualiza, e a leitura voltaria a ficar *antiga*.
> - O endpoint não é documentado publicamente e pode mudar ou limitar consultas (resposta 429) sem aviso.
> - Em caso de falha, o card mostraria a última leitura marcada como antiga, nunca um número inventado.

### 1. Localize o script do `statusLine`

Ao abrir o QuotaDesk **v0.5.0**, ele cria e mantém o script automaticamente em:

- `%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1`

Anote o caminho completo com o seu usuário do Windows, por exemplo `C:\Users\<seu-usuario>\AppData\Local\com.quotadesk.opensource.dev\claude-statusline.ps1`.

No macOS, o script é em `sh` e fica em `~/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh`. Ele lê o JSON com o `plutil`, que já vem no macOS: não precisa de `jq` nem de Python.

> Se você atualizou da versão anterior (`.NET 10.0`), confira se o seu `settings.json` não ficou apontando para pastas antigas (`Desktop\Git Projects\...` ou `%LOCALAPPDATA%\Programs\QuotaDesk`).

### 2. Edite o `settings.json` do Claude Code

1. Feche o Claude Code.
2. Faça uma cópia de segurança de `%USERPROFILE%\.claude\settings.json` (se não existir, crie `{}`).
3. Aponte a chave `statusLine` para o script em `com.quotadesk.opensource.dev`, com barras dobradas `\\`:

```json
"statusLine": {
  "type": "command",
  "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<seu-usuario>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\""
}
```

No macOS, o arquivo é `~/.claude/settings.json` e a chave fica assim (o `$HOME` é expandido pelo shell):

```json
"statusLine": {
  "type": "command",
  "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
}
```

Se quiser também os avisos e animações em tempo real, mescle as chaves `hooks` de `claude-settings-additions.template.json` sem apagar os hooks que você já tiver. O Claude Code aceita um único `statusLine`.

### 3. Confira

1. Com o QuotaDesk aberto, abra o Claude Code **no terminal** e mande qualquer mensagem.
2. O card do Claude passa a mostrar as cotas sem `~` e grava `claude-limits.json` na pasta do perfil (`%LOCALAPPDATA%\com.quotadesk.opensource.dev\` no Windows, `~/Library/Application Support/com.quotadesk.opensource.dev/` no macOS). A linha de status do terminal mostra `Claude 5h: N% restante`.
3. Enquanto o Claude trabalha, o personagem digita; quando pede permissão, o ícone de sino no topo exibe o contador de pendências e o Windows mostra a notificação.

### Manter a cota atualizada sem abrir o terminal

A aba *Code* do app Claude e o chat não rodam o statusLine. Quando quiser a cota exata, use o menu do card do Claude › **Abrir Claude Code no terminal**: uma mensagem qualquer já atualiza a cota.

**Se não aparecer:**

| Sintoma | O que fazer |
|---|---|
| *Sem dados de cota.* | Use o Claude Code no terminal uma vez (statusLine) ou abra o app Claude (histórico estimado). |
| Cotas com `~` e *Dados do statusLine vencidos.* | O statusLine não roda há mais de 30 min. Abra o Claude Code no terminal (menu do card › *Abrir Claude Code no terminal*). |
| *Porta local 32871 ocupada* | Outro programa usa a porta dos hooks, ou há duas cópias do QuotaDesk instaladas. Feche a outra e reabra. |
| Estado nunca muda (*nenhum evento recebido ainda*) | Os hooks não estão no `settings.json` certo ou o Claude Code foi aberto antes da edição. Reabra o Claude Code. |

**Privacidade:** dos hooks o QuotaDesk usa só o id da sessão, o nome da ferramenta, o tipo de notificação e o nome da pasta. Prompts e respostas não são lidos nem gravados. As falas reais do personagem ("Editando um arquivo") saem só do nome da ferramenta; desligue em **Configurações › Avisos › Falas reais dos agentes**.

---

## Antigravity

**Mostra:** cota por grupo de modelos (por exemplo Gemini, e Claude e GPT).

1. Abra o Google Antigravity e entre na sua conta.
2. Pronto. O QuotaDesk encontra o servidor local do Antigravity e lê a cota e o estado a cada minuto (com o Antigravity fechado, tenta de novo a cada 30 segundos).

**De onde vem:** o QuotaDesk só aceita o processo `language_server` da pasta de instalação do Antigravity, e só conversa com ele pelo `127.0.0.1`. O token dessa sessão local fica na memória e nunca é gravado. No macOS, ele procura o `language_server` de `Antigravity.app` (em `/Applications` ou `~/Applications`) com o `ps` do sistema e as portas locais com o `lsof`; os arquivos de descoberta citados abaixo ficam em `~/.gemini/antigravity/daemon/`.

**Se não aparecer:** *Abra o Antigravity para consultar a cota.* significa que ele está fechado ou ainda iniciando. Com o Antigravity fechado, o card mostra a última leitura marcada como antiga.

**Antigravity 2.34 ou mais novo:** o servidor local passou a receber o token da sessão em sigilo, pela entrada padrão (`--read_host_bridge_token_from_stdin`), e não o mostra mais na linha de comando. Na versão **v0.5.0** (Tauri 2 + Rust), o app descobre o servidor pelos arquivos `%USERPROFILE%\.gemini\antigravity\daemon\hub_<porta>.json` e `ls_<id>.json`, validando o PID ativo e a porta que ele escuta. Esse arquivo não é documentado pelo Google e pode mudar; sem ele, o card mostra *Antigravity aberto · servidor local não encontrado*. A forma oficial continua sendo as **Configurações** do Antigravity ou `/usage` (ou `/quota`) no `agy`.

---

## Magnific

**Mostra:** saldo de créditos, quanto você gasta por dia e quando o saldo acaba nesse ritmo. Aparece no card **Criativos**.

1. Abra **Configurações › Conexões › + Adicionar** (ou o menu `⋯` do card / bandeja).
2. O navegador abre o login oficial da Magnific. Entre e autorize o acesso.
3. Volte ao QuotaDesk. O saldo aparece em alguns segundos.

**De onde vêm os dados:** o MCP oficial da Magnific (`mcp.magnific.com`), só com ferramentas de leitura de saldo. O token OAuth fica no banco local `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, protegido com Windows DPAPI.

**Trocar de conta:** menu do card › **Trocar conta…** ou **Configurações › Conexões › Gerenciar**. Se o navegador entrar direto na mesma conta, saia dela no site da Magnific antes.

**Se não aparecer:**

| Mensagem | O que fazer |
|---|---|
| *Conecte ou reautorize Magnific…* | O login expirou ou foi revogado. Conecte de novo. |
| *Não foi possível consultar os créditos do Magnific…* | Falha de rede ou do serviço. O card mantém a última leitura marcada como desatualizada. |

---

## OpenRouter

**Mostra:** saldo em US$, gasto por dia e previsão de quando o saldo acaba.

1. Abra **Configurações › Conexões › + Adicionar** (ou o menu `⋯` do card / bandeja).
2. Entre na OpenRouter no navegador e autorize.
3. Volte ao QuotaDesk.

**De onde vêm os dados:** o MCP oficial da OpenRouter (`mcp.openrouter.ai/mcp`). O token OAuth fica no banco local `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, protegido com Windows DPAPI.

**Trocar de conta:** menu do card › **Trocar conta…** ou **Configurações › Conexões › Gerenciar**.

**Se não aparecer:** *Conecte ou reautorize OpenRouter…* pede um novo login. *Não foi possível consultar o saldo do OpenRouter* tenta de novo e mantém a última leitura.

**O login vale 7 dias.** A OpenRouter não renova esse login sozinha: depois de uma semana, escolha **Conectar OpenRouter** de novo. A chave criada tem limite de US$ 0, de propósito: ela só serve para ler o saldo.

**Conta de organização e chaves pessoais:** se a chave for criada num workspace de organização em que você não é admin, o QuotaDesk usa automaticamente o fallback `get-current-key` no MCP oficial para ler o limite e o gasto da sua chave atual. Se mesmo assim não houver saldo acessível, conecte sua chave pessoal (`Default`) ou peça autorização a um admin.

---

## Figma

**Mostra:** se o serviço **Figma Agent** está operacional, degradado ou fora do ar.

Não há nada a configurar. O QuotaDesk lê a página pública `status.figma.com` uma vez por hora. É o status global do serviço: não verifica os créditos nem as tarefas da sua conta.

---

## Cadastro de providers

1. Abra **Configurações › Conexões › + Adicionar** ou **Gerenciar**.
2. Escolha um provedor e o tipo de conexão. Informe um nome para identificar a conta; campos secretos aparecem mascarados e são salvos no banco local com criptografia **Windows DPAPI**.
3. Ative ou desative cada linha separadamente. Use **Verificar** apenas quando quiser testar a fonte. **Editar** permite trocar conta/configuração; **Remover** pede confirmação e apaga a credencial local daquela conexão.
4. O painel consolidado de custo, tokens e limites será implementado em uma próxima etapa.

O mesmo provedor pode ter conexões independentes. Claude pode ter **Claude subscription** para os limites locais do plano e **Anthropic API** para tokens/custo da organização ao mesmo tempo. Elas têm contas, estados e dados separados.

| Conexão | O que a fonte informa | O que ela não informa |
|---|---|---|
| Claude subscription | Janelas de limite lidas dos arquivos locais do Claude Code/Desktop | Histórico de tokens, custo ou preço da assinatura |
| Anthropic API | Tokens e custo reportado pela organização em USD (30 dias) | Limites do plano Claude Pro/Max; não separa automaticamente Claude Code da organização inteira |
| Codex subscription | Limites de conta e resets extras lidos pelo app-server local do Codex | Histórico de tokens e custo |
| Google Antigravity | Limites de uso por grupo disponíveis no leitor local | Histórico de tokens e custo |
| OpenRouter / Magnific | Saldo de créditos (`get-credits` / `get-current-key` na OpenRouter) e ritmo estimado | Tokens usados e custo real por modelo |
| Figma | Estado global público do serviço na página de status | Uso, cobrança ou limites da sua conta |

O QuotaDesk não consulta tabelas de preço para estimar custo de tokens. Linhas de taxa de assinatura, estimativa e equivalência de API ficam vazias quando não há um valor de origem; um painel não interpreta isso como custo zero.

**Anthropic API:** a chave deve ser uma credencial Admin API ou Analytics com o escopo requerido pela organização. A atualização envia chave, intervalo de datas e parâmetros de agregação diretamente a `api.anthropic.com`; não envia prompts e não chama modelos. A Analytics API é beta, tem atraso típico de horas (podendo chegar a 24 h), e restringe consultas a 31 dias por chamada e aos últimos 365 dias. Uso/custo da organização pode incluir outros apps e usuários da organização, não apenas Claude Code. Se você não tiver uma chave organizacional, deixe essa conexão sem configurar.

Um painel futuro separará valores reportados, estimativas, taxas de assinatura, créditos e tokens conforme os dados de cada fonte. O cadastro atual mantém essas conexões separadas sem afirmar que uma leitura de saldo representa tokens ou custo real.

## Extras

- **Clima real na janela:** **Configurações › Conexões › Clima** — busque sua cidade ou digite coordenadas (`-23.55, -46.63`). Dados gratuitos do **Open-Meteo** com reserva **MET Norway** (recebem apenas posição arredondada para ~1 km).
- **Mini monitor e Simulador:** **Configurações › Monitores › Segunda tela (mini monitor)** ou **Abrir prévia (Simulador Turing 3,5")**. Feche antes o software do fabricante da tela USB. Personalize providers por tela (1, 2 ou 3), tamanho da fonte e oculte personagens se desejar leitura à distância.

## Onde ficam os dados e como desconectar tudo

Tudo fica em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` com tokens protegidos por Windows DPAPI e `window-state.json`). Para desconectar Magnific, OpenRouter ou Anthropic API, use **Configurações › Conexões › Gerenciar › Remover** (ou apague a pasta acima após fechar o app). Para revogar também do lado do serviço, remova a autorização no site de cada ferramenta.

Nunca anexe esses arquivos em issues: veja o [SECURITY.md](../SECURITY.md).

Falta uma ferramenta? Veja [como adicionar uma nova](../AGENTS.md#tutorial-adicionar-uma-ferramenta).
