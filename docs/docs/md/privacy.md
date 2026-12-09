# Privacidade e segurança

Tudo roda localmente na sua máquina: o QuotaDesk não envia prompts, não chama modelos de IA e não coleta telemetria.

## O que o QuotaDesk lê

- **Codex:** limites da conta pelo `codex app-server` (`account/rateLimits/read`) e apenas tipos de eventos/metadados locais dos logs de sessão em `%USERPROFILE%\.codex\sessions`. O conteúdo das mensagens nunca é lido. Só quando você abre **Histórico de uso…** no card do Codex, o QuotaDesk também consulta, em modo somente leitura, o banco local de estado do Codex (`%USERPROFILE%\.codex\state_*.sqlite`), e apenas as colunas de modelo, provedor do modelo, contador de tokens e datas das threads. Títulos, primeiras mensagens, pastas de projeto e conteúdo de mensagens nunca são consultados, e esses totais são exibidos na janela sem serem gravados pelo QuotaDesk.
- **Claude Code:** o cache gravado pelo `statusLine` em `claude-limits.json`, o histórico local do app Claude (somente timestamps/cadência quando aplicável) e os hooks locais. Dos hooks usa só identificador de sessão, nome da ferramenta, tipo de notificação e nome da pasta; nada é enviado ou salvo fora da memória. Se você ativar **Usar cota do T3 Code**, o QuotaDesk lê apenas a seção de limites (percentuais e renovação) do cache local do perfil padrão do T3 Code, em `%USERPROFILE%\.t3\caches\claudeAgent.json`. O resto do arquivo (login, modelos, comandos) é ignorado e nada é escrito no T3 Code. O botão **Configurar linha de status** só altera `%USERPROFILE%\.claude\settings.json` quando você clica, preserva seus hooks e se recusa a substituir uma linha de status personalizada.
- **Antigravity:** servidor local em `127.0.0.1`, lendo o token temporário via processo ou arquivo de descoberta em `%USERPROFILE%\.gemini\antigravity\daemon\hub_*.json` / `ls_*.json`. O token permanece apenas em memória durante a consulta e nunca é gravado em disco ou log. Quando o servidor local não responde, o QuotaDesk pode executar o comando oficial `agy usage --json` (somente leitura, sem enviar prompts nem usar credenciais suas).
- **Cursor, Kimi Code e OpenCode Go:** leitores locais somente leitura para cota e renovação.
- **Magnific e OpenRouter:** somente ferramentas de leitura de saldo/chave nos MCPs oficiais (`mcp.magnific.com` e `mcp.openrouter.ai`), autenticadas por você via OAuth no navegador.
- **Anthropic API (opcional):** envia apenas sua chave Admin/Analytics (fornecida manualmente por você) e o intervalo solicitado diretamente para `https://api.anthropic.com` para consultar agregados de consumo de 30 dias. Nunca lê credenciais do Claude Code.
- **Figma:** lê apenas a página pública `status.figma.com`.

## Rede

O QuotaDesk faz conexões externas exclusivamente para:

- `mcp.magnific.com` e `mcp.openrouter.ai` (saldo MCP oficial, quando conectado);
- `api.anthropic.com` (apenas se você cadastrar uma conexão opcional **Anthropic API**);
- `status.figma.com` (página pública de status);
- `api.github.com` (somente quando você clica em **Verificar atualização do QuotaDesk**, em **Configurações › Sobre**: consulta a última release pública, sem enviar identificador nem dados da sua conta);
- Clima opcional: `geocoding-api.open-meteo.com` (recebe só o termo buscado; coordenadas digitadas não passam por ele), `api.open-meteo.com` e reserva `api.met.no` (recebem posição arredondada para cerca de 1 km a cada 30 min, ambos CC BY 4.0).

O receptor de hooks escuta apenas em loopback (`127.0.0.1:32871`) e recusa requisições de navegadores web.

## Dados guardados localmente (v0.5.0)

Todo o armazenamento local fica isolado em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**:

| Arquivo | O que guarda |
|---|---|
| `quotadesk.sqlite3` | Preferências do painel, conexões configuradas e o histórico local de uso (veja abaixo); tokens OAuth e chaves de API ficam criptografados com **Windows DPAPI** (somente o seu usuário nesta máquina consegue descriptografar) |
| `window-state.json` | Última posição e estado da janela |
| `claude-statusline.ps1` / `claude-limits.json` | Script da linha de status e último snapshot percentual/renovação gravado pelo Claude Code |
| `claude-use-t3-cache` | Arquivo vazio que marca que você ativou **Usar cota do T3 Code**; apague-o (ou desative a opção) para parar a leitura |

**Histórico de uso** (tabela `usage_history` em `quotadesk.sqlite3`, usada pelo gráfico de **Histórico de uso…** no menu do card): para cada janela de cota lida com sucesso, guarda a data e hora da leitura, o provedor, o nome da janela, o percentual usado, o valor em US$ ou créditos quando o provedor informa e o horário de renovação. Não guarda leituras desatualizadas ou com erro, prompts, respostas, conteúdo de sessões nem payload bruto dos provedores. Valores iguais são gravados no máximo a cada 5 minutos por janela, e registros com mais de 90 dias são apagados automaticamente. Para apagar o histórico antes disso, feche o QuotaDesk e remova o perfil local (veja *Desconectar tudo*). Nada disso é enviado para fora da máquina.

> **Nota para quem migrou da v0.4.0 (.NET WinForms):** a versão legada gravava em `%LOCALAPPDATA%\AIUsageMonitor`. O app Tauri mantém seu diretório separado em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Desconectar tudo

1. Abra **Configurações › Conexões › Gerenciar** e clique em **Remover** nas conexões que deseja apagar (isso remove as credenciais DPAPI do banco local).
2. Para revogar também no serviço externo, remova a autorização nas configurações da sua conta Magnific, OpenRouter ou Anthropic.
3. Para apagar todo o perfil local, feche o QuotaDesk e remova a pasta `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Ao pedir ajuda

Nunca anexe `quotadesk.sqlite3`, `window-state.json`, arquivos `*.dat` legados, `settings.json` ou capturas contendo tokens, e-mails ou caminhos pessoais em issues e pull requests.

## Reportar uma vulnerabilidade

Não abra uma issue pública. Use **Security › Report a vulnerability** no repositório (aviso privado do GitHub), descrevendo o problema, como reproduzir e o impacto. Veja as regras completas no [SECURITY.md](https://github.com/srbunnie/QuotaDesk/blob/main/SECURITY.md).
