# Conectar o Claude Code

Uma configuração única no `settings.json` do Claude Code liga a cota exata e o estado em tempo real de cada sessão.

**Mostra:** cotas de 5 horas e semanal (exatas), o estado em tempo real de cada sessão, os pedidos de permissão ou perguntas esperando por você e, opcionalmente, o custo de 30 dias da **Anthropic API**.

## As fontes de leitura

**Se você usa o Claude pelo T3 Code:** em **Configurações › Conexões › Consumo**, selecione **Usar cota do T3 Code**. O QuotaDesk lê o cache local do perfil padrão, mostrando a hora da amostra registrada pelo T3 Code. O intervalo de atualização do QuotaDesk só controla a leitura do arquivo. Se você usa outra conta ou outro perfil no T3 Code, confira o perfil antes de ativar.

1. **statusLine do Claude Code no terminal (exata):** após cada resposta no terminal, o Claude Code entrega os limites exatos da assinatura ao script do QuotaDesk, com validade de 30 minutos para leitura exata.
2. **Histórico do app Claude (desktop):** quando o `statusLine` ainda não foi configurado ou tem mais de 30 min sem rodar, o QuotaDesk usa o histórico local como reserva e marca os valores com `~` (estimado). Ele fica em `%APPDATA%\Claude\plan-usage-history.json` no Windows e em `~/Library/Application Support/Claude/plan-usage-history.json` no macOS, e só recebe amostras enquanto o app Claude está aberto.
3. **Hooks locais:** dizem em tempo real se a sessão está trabalhando, esperando você ou parada.
4. **Anthropic API (opcional):** cadastrada em **Configurações › Conexões › + Adicionar** com uma chave Admin/Analytics própria para acompanhar gasto mensal em USD separadamente.

## 1. Localize o script `statusLine` do QuotaDesk

No Windows e no macOS, abra **Configurações › Conexões › Consumo** na assinatura do Claude e clique em **Configurar linha de status**. Se o Claude já tiver uma linha de status personalizada, siga os passos manuais abaixo. Abra uma nova sessão interativa do Claude Code depois de configurar. O botão **Verificar consumo** lê a última amostra entregue pelo Claude.

Ao abrir o QuotaDesk **v0.5.0**, ele cria e mantém o script automaticamente na pasta de perfil local:

```text
%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1
```

- Substitua `<seu-usuario>` pelo seu usuário do Windows ao montar o caminho completo (`C:\Users\<seu-usuario>\AppData\Local\com.quotadesk.opensource.dev\claude-statusline.ps1`).
- Ao atualizar de uma versão anterior (como `.NET 10.0` / `0.4.0`), confira se o seu `settings.json` **não ficou apontando** para pastas antigas (`Desktop\Git Projects\...` ou `%LOCALAPPDATA%\Programs\QuotaDesk`), pois nesse caso o novo app não receberá as leituras exatas.
- No macOS, o script é em `sh`, lê o JSON com o `plutil` do sistema e fica em `~/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh`.

## 2. Edite o `settings.json` do Claude Code

1. Feche sessões abertas do Claude Code.
2. Faça uma cópia de segurança de `%USERPROFILE%\.claude\settings.json`. Se não existir, crie `{}`.
3. Adicione ou atualize a chave `statusLine` apontando para o script da v0.5.0 (com barras dobradas `\\`):

```json
"statusLine": {
  "type": "command",
  "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<seu-usuario>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\""
}
```

No macOS, edite `~/.claude/settings.json`:

```json
"statusLine": {
  "type": "command",
  "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
}
```

Se também quiser os avisos instantâneos de permissão/pergunta e animação em tempo real, mescle o bloco `hooks` de `claude-settings-additions.template.json` (porta local `127.0.0.1:32871`) sem apagar seus hooks existentes. O Claude Code aceita apenas um `statusLine`.

## 3. Confira

1. Com o QuotaDesk aberto, abra o Claude Code **no terminal** e envie qualquer mensagem.
2. O card do Claude passa a exibir as cotas sem `~` (e sem sufixo antigo), gravando apenas timestamp, percentual e renovação em `claude-limits.json` na pasta do perfil (`%LOCALAPPDATA%\com.quotadesk.opensource.dev\` no Windows, `~/Library/Application Support/com.quotadesk.opensource.dev/` no macOS).
3. Quando o Claude pede permissão ou faz uma pergunta, o ícone de sino no topo exibe a contagem de pendências e o Windows mostra a notificação.

## Se não aparecer

| Sintoma | O que fazer |
|---|---|
| *Sem dados de cota* ou valores com `~` | Confira se `statusLine` em `%USERPROFILE%\.claude\settings.json` aponta exatamente para `%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1` e envie uma mensagem no Claude Code de terminal. No macOS, o caminho é `~/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh`. |
| Caminho antigo após atualizar | Se você usava a versão `.NET 10.0` / pasta de código-fonte, troque o caminho antigo no `settings.json` do Claude pelo caminho em `com.quotadesk.opensource.dev`. |
| *Porta local 32871 ocupada* | Outro processo usa a porta dos hooks ou há outra instância aberta. Feche a cópia duplicada e reabra. |
| Estado de atividade nunca muda | Confirme se `hooks` está no `settings.json` e reinicie a sessão do Claude Code. |

## Privacidade

O script `claude-statusline.ps1` (ou `claude-statusline.sh`, no macOS) grava apenas o horário, o percentual usado e o reset das janelas de 5 horas e semanal. Dos hooks, o QuotaDesk usa apenas id de sessão, nome de ferramenta, tipo de notificação e nome da pasta — nunca lê credenciais de login do Claude nem prompts/respostas.
