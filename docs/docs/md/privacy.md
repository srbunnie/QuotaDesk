# Privacidade e segurança

O QuotaDesk guarda preferências e histórico no dispositivo. O app não envia prompts, não chama modelos de IA e não coleta telemetria própria. Fontes ativas podem acessar a rede conforme descrito abaixo.

## O que o QuotaDesk lê

- **Codex:** limites da conta pelo `codex app-server` (`account/rateLimits/read`) e apenas tipos de eventos/metadados locais dos logs de sessão em `%USERPROFILE%\.codex\sessions`. O app extrai metadados, sem usar o conteúdo das mensagens para exibição, histórico ou transmissão. Só quando você abre **Histórico de uso…** no card do Codex, o QuotaDesk também consulta, em modo somente leitura, o banco local de estado do Codex (`%USERPROFILE%\.codex\state_*.sqlite`), e apenas as colunas de modelo, provedor do modelo, contador de tokens e datas das threads. Títulos, primeiras mensagens, pastas de projeto e conteúdo de mensagens nunca são consultados, e esses totais são exibidos na janela sem serem gravados pelo QuotaDesk.
- **Cotas para agentes (opcional):** o acesso começa desligado. Quando você liga **Permitir consulta** em **Configurações › Contas**, o QuotaDesk grava quanto resta em cada conta (Codex, Claude, Antigravity e saldo do OpenRouter) em `quota-reader/snapshot.json`. O arquivo tem valores, horários e apelidos como `codex:local`. Para o Codex, o app confere a conta em uso pelo `account/read` e guarda apenas um resumo do e-mail com sal. A CLI e o MCP leem esse arquivo no próprio computador, sem rede, e deixam de informar valores quando o app não está cuidando dele. Um agente também pode pedir uma leitura nova: ele deixa um arquivo vazio na mesma pasta, e quem consulta a conta é o app, no máximo uma vez por minuto. Veja [Cotas para agentes](agent-quotas.md).
- **Claude Code:** com a assinatura ligada, o QuotaDesk roda o comando oficial `/usage` do Claude Code a cada 5 minutos, em modo seguro, e mais vezes nos 10 minutos seguintes a uma renovação ou quando você ou um agente autorizado pedem: sem ferramentas, sem servidores MCP, sem gravar a sessão e fora das pastas dos seus projetos. Isso não chama modelos nem usa a sua cota; se o Claude Code informar qualquer consumo, a consulta para até você reabrir o app. Só os percentuais e os horários são guardados, e o resto da resposta é descartado. As fontes de apoio são o `claude-limits.json` gravado pela linha de status, o histórico local do app Claude e, se você ativar **Usar cota do T3 Code**, a seção de limites do cache do perfil padrão em `%USERPROFILE%\.t3\caches\claudeAgent.json`. O resto desse arquivo (login, modelos, comandos) é ignorado e nada é escrito no T3 Code. Dos hooks locais, o app usa só o id da sessão, o nome da ferramenta, o tipo de notificação e o nome da pasta, e apenas na memória. **Configurar linha de status** só altera `%USERPROFILE%\.claude\settings.json` quando você clica, preserva seus hooks e não troca uma linha de status personalizada.
- **Antigravity:** A CLI oficial do Antigravity consulta cotas usando seu login existente. O QuotaDesk usa apenas os dados de cota necessários. A consulta ao servidor interno e a leitura de tokens de sessão foram desativadas.
- **Cursor, Kimi Code e OpenCode Go:** Pausados. Esta versão não lê suas credenciais nem consulta esses serviços. Conexões e histórico anteriores podem ser removidos do perfil local.
- **Magnific e OpenRouter:** O OpenRouter lê o saldo pelo MCP oficial após autorização OAuth no navegador. O app chama apenas a ferramenta de saldo. O Magnific está pausado enquanto se confirma o enquadramento de um monitor automatizado nos termos do serviço.
- **Anthropic API (opcional):** envia apenas sua chave Admin/Analytics (fornecida manualmente por você) e o intervalo solicitado diretamente para `https://api.anthropic.com` para consultar agregados de consumo de 30 dias. Nunca lê credenciais do Claude Code.
- **Figma:** lê apenas a página pública `status.figma.com`.

## Rede

O Codex, o Claude Code e a CLI do Antigravity consultam os próprios provedores com o login que você já tem. O QuotaDesk também faz consultas diretas aos serviços abaixo.

- `mcp.openrouter.ai` (saldo da conta, quando conectado);
- `api.anthropic.com` (apenas se você cadastrar uma conexão opcional **Anthropic API**);
- `status.figma.com` (página pública de status);
- `api.github.com` (somente quando você clica em **Verificar atualização**, em **Configurações › Sobre**: consulta a última release pública, sem enviar identificador nem dados da sua conta);
- O clima online está pausado. As preferências continuam locais e o app não envia coordenadas nem buscas aos serviços de clima.

O receptor de hooks escuta apenas em loopback (`127.0.0.1:32871`) e recusa requisições de navegadores web.

## Dados guardados localmente

Todo o armazenamento local fica isolado em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**:

| Arquivo | O que guarda |
|---|---|
| `quotadesk.sqlite3` | Preferências do painel, conexões configuradas e o histórico local de uso (veja abaixo); tokens OAuth e chaves de API ficam criptografados com **Windows DPAPI** (somente o seu usuário nesta máquina consegue descriptografar) |
| `window-state.json` | Última posição e estado da janela |
| `claude-statusline.ps1` / `claude-limits.json` | Script da linha de status e último snapshot percentual/renovação gravado pelo Claude Code |
| `claude-use-t3-cache` | Arquivo vazio que marca que você ativou **Usar cota do T3 Code**; apague-o (ou desative a opção) para parar a leitura |
| `claude-renewals.json` | Quando cada cota do Claude renovou pela última vez, para um número antigo não voltar a parecer atual |
| `claude-usage` | Pasta vazia de onde a consulta do Claude roda, longe dos seus projetos |
| `quota-reader` | As cotas publicadas para os agentes (`snapshot.json`), quais contas podem ser consultadas (`access.json`, ou `access-off.json` com a consulta desligada) duas travas vazias (`snapshot.lock` e `publisher.lock`) e, por alguns segundos, o pedido de leitura de um agente (`refresh-…`, também vazio) |

**Histórico de uso** (tabela `usage_history` em `quotadesk.sqlite3`, usada pelo gráfico de **Histórico de uso…** no menu do card): para cada janela de cota lida com sucesso, guarda a data e hora da leitura, o provedor, o nome da janela, o percentual usado, o valor em US$ ou créditos quando o provedor informa e o horário de renovação. Não guarda leituras desatualizadas ou com erro, prompts, respostas, conteúdo de sessões nem payload bruto dos provedores. Valores iguais são gravados no máximo a cada 5 minutos por janela, e registros com mais de 90 dias são apagados automaticamente. Para apagar o histórico antes disso, feche o QuotaDesk e remova o perfil local (veja *Desconectar tudo*). Nada disso é enviado para fora da máquina.

> **Nota para quem migrou da v0.4.0 (.NET WinForms):** a versão legada gravava em `%LOCALAPPDATA%\AIUsageMonitor`. O app Tauri mantém seu diretório separado em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Desconectar tudo

1. Em **Configurações › Contas**, clique em **Mais opções** na linha de cada conta e escolha **Remover conta**. Isso apaga do banco local as credenciais protegidas por DPAPI.
2. Para revogar também no serviço externo, remova a autorização nas configurações da sua conta Magnific, OpenRouter ou Anthropic.
3. Para apagar todo o perfil local, feche o QuotaDesk e remova a pasta `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Ao pedir ajuda

Nunca anexe `quotadesk.sqlite3`, `window-state.json`, arquivos `*.dat` legados, `settings.json` ou capturas contendo tokens, e-mails ou caminhos pessoais em issues e pull requests.

## Reportar uma vulnerabilidade

Não abra uma issue pública. Use **Security › Report a vulnerability** no repositório (aviso privado do GitHub), descrevendo o problema, como reproduzir e o impacto. Veja as regras completas no [SECURITY.md](https://github.com/srbunnie/QuotaDesk/blob/main/SECURITY.md).
