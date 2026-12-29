# Conectar o Claude Code

Basta ter o Claude Code instalado e logado: o QuotaDesk lê a cota sozinho, sem terminal aberto e sem gastar nada dela.

**Mostra:** cotas de 5 horas e semanal, com o horário de renovação. Com um passo opcional, mostra também o estado de cada sessão e os pedidos esperando por você.

## Passo a passo

1. Instale o Claude Code 2.1.273 ou mais novo pelo [instalador oficial](https://code.claude.com/docs/en/setup) e entre com a sua conta.
2. No QuotaDesk, abra **Configurações › Contas**. Se o Claude não estiver na lista, clique em **+ Adicionar conta** e escolha **Assinatura Claude**.
3. Clique em **Verificar agora**.

Para ver a sua versão, rode `claude --version` no terminal.

## De onde vêm os dados

O QuotaDesk pergunta ao próprio Claude Code, com o comando oficial `/usage` em modo seguro:

- a cada 5 minutos. Se falhar, tenta de novo em 1 minuto. Quando uma cota renova, pergunta a cada 15 segundos por até 2 minutos, e depois a cada minuto por mais 8, até ver a nova. Você, com `F5`, ou um agente autorizado podem pedir antes, até uma vez por minuto;
- sem ferramentas, sem servidores MCP, sem gravar a sessão e fora das pastas dos seus projetos;
- sem usar a sua cota. Se o Claude Code informar qualquer consumo, a consulta para até você reabrir o QuotaDesk.

Só os percentuais e os horários são guardados. O resto da resposta é descartado, e o seu login nunca é lido.

## Outras fontes

Se a consulta ficar 10 minutos sem resposta, o cartão usa a primeira destas fontes que tiver uma leitura mais nova que isso. Todas ficam no seu computador, e duas nunca são misturadas. Quando uma cota renova, o percentual antigo sai até a próxima leitura.

| Fonte | Como ligar | O que esperar |
|---|---|---|
| **Cache do T3 Code** | **Mais opções** › **Usar cota do T3 Code** | O que o T3 Code leu por último no perfil padrão. Confira antes se é a mesma conta |
| **Linha de status** | **Mais opções** › **Configurar linha de status** | Chega a cada resposta do Claude Code no terminal. Uma sessão parada pode repetir um número antigo |
| **App Claude** | Nada, basta o app aberto | Aproximada. Uma amostra a cada 15 minutos, sem horário de renovação: sozinha, não percebe que a cota renovou. Pode ser de outra conta |

As duas últimas aparecem só no cartão. Os [agentes](agent-quotas.md) recebem apenas a consulta oficial e o cache do T3 Code.

**Configurar linha de status** acrescenta a chave `statusLine` ao `settings.json` do Claude Code e preserva os seus hooks. Se você já tem uma linha de status própria, ela fica como está. Depois, abra uma sessão nova do Claude Code.

Para fazer à mão, aponte a chave para o script que o QuotaDesk mantém na pasta do perfil. No Windows, edite `%USERPROFILE%\.claude\settings.json` e troque `<seu-usuario>` pelo seu usuário:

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

Se você veio da versão 0.4.0, confira se a chave não aponta para a pasta antiga.

## Estado das sessões em tempo real (opcional)

Com os hooks, o personagem trabalha quando o Claude trabalha, e o Windows avisa quando ele espera por você.

1. Abra o [modelo de hooks](https://github.com/srbunnie/QuotaDesk/blob/main/apps/desktop/claude-code-hooks.template.json).
2. Copie o bloco `hooks` para o `settings.json` do Claude Code, sem apagar os hooks que você já tem.
3. Abra uma sessão nova do Claude Code.

Os avisos vão só para `127.0.0.1:32871`, dentro do seu computador.

## Custo da Anthropic API (opcional)

Em **+ Adicionar conta**, escolha **Anthropic API** e cole uma chave Admin. O cartão passa a mostrar o gasto dos últimos 30 dias, separado da assinatura. A chave fica protegida pelo Windows.

## Se não aparecer

| O que aparece | O que fazer |
|---|---|
| *Claude Code não encontrado neste computador* | Instale pelo instalador oficial. O QuotaDesk procura o `claude.exe` em `%USERPROFILE%\.local\bin` e no `PATH`. |
| *Esta versão do Claude Code não informa a cota* | Atualize para a 2.1.273 ou mais nova e clique em **Verificar agora**. |
| *Consulta do Claude suspensa até reiniciar* | O Claude Code informou consumo durante a consulta. Feche e abra o QuotaDesk. |
| *Porta local 32871 ocupada* | Outro programa, ou outra cópia do QuotaDesk, usa a porta dos hooks. Feche-o e reabra o QuotaDesk. |
| O personagem nunca muda | Confira se o bloco `hooks` está no `settings.json` e abra uma sessão nova do Claude Code. |

## Privacidade

O QuotaDesk não lê o login, as conversas nem os projetos do Claude. Da consulta e da linha de status ficam só o horário, o percentual e a renovação. Dos hooks, só o id da sessão, o nome da ferramenta, o tipo de aviso e o nome da pasta, e apenas na memória. Veja [Privacidade](privacy.md).
