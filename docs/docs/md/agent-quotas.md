# Cotas para agentes

Deixe o Claude Code, o Codex e o T3 Code verem quanto resta em cada conta antes de começar uma tarefa.

O QuotaDesk já acompanha suas cotas. Com esta opção ligada, os agentes deste computador recebem os mesmos números em uma resposta curta, sem navegador, sem senha e sem gastar cota. O acesso começa desligado e existe só no Windows.

O recurso exige [QuotaDesk 0.6.0 ou posterior no Windows](install.md).

## 1. Ligue o acesso

1. Abra **Configurações › Contas**.
2. Em **Cotas para agentes**, ligue **Permitir consulta**.
3. Espere a lista preencher. Ela mostra exatamente o que os agentes recebem.

O QuotaDesk vincula a conta do Codex que estiver em uso nesse momento. Se você entrar com outra depois, a linha do Codex avisa e oferece **Vincular esta conta**. Até lá, os agentes ficam sem o número do Codex, em vez de receber o da conta errada.

Do Claude, os agentes recebem a resposta do Claude Code à consulta oficial ou, se você ligou essa opção, o cache do T3 Code. A linha de status e o app Claude aparecem só no cartão.

## 2. Adicione o QuotaDesk ao agente

O jeito mais simples é pedir ao próprio agente:

1. Clique em **Copiar configuração**.
2. Cole numa conversa e escreva *adicione este servidor MCP*.
3. Abra uma conversa nova. As que já estavam abertas não enxergam o servidor.

Para fazer à mão, use o passo da sua ferramenta.

**Claude Code**, no PowerShell:

```powershell
claude mcp add --scope user quotadesk -- "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" mcp --stdio
```

**Codex**, no PowerShell:

```powershell
codex mcp add quotadesk -- "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" mcp --stdio
```

**T3 Code:** nas configurações, abra **Servidores MCP** e clique em **Adicionar servidor**. O nome é `quotadesk`, o comando é o caminho do `quotadesk-cli.exe` e os argumentos são dois: `mcp` e `--stdio`. Se você já adicionou o servidor ao Claude Code ou ao Codex, ele aparece na lista dos seus agentes e basta clicar em **Adicionar**.

O caminho acima é o do instalador comum. Pelo comando do PowerShell, o arquivo fica em `%LOCALAPPDATA%\Programs\QuotaDesk`. Pelo MSI, em `%ProgramFiles%\QuotaDesk`. Na dúvida, use o caminho que vem em **Copiar configuração**.

## 3. Pergunte

Escreva *quanto resta das minhas cotas?* O agente chama a ferramenta `quota_status` e recebe algo assim (dados inventados):

```json
{
  "v": 1,
  "collector": "active",
  "routes": {
    "claude:local": {
      "5h": 35.0,
      "7d": 71.0,
      "state": "fresh",
      "expires_at": "2026-12-28T15:59:10Z",
      "account": "local_login",
      "billing": "subscription"
    },
    "openrouter:local": {
      "balance": null,
      "state": "unavailable",
      "expires_at": null,
      "account": "local_login",
      "billing": "prepaid"
    }
  }
}
```

| Campo | O que diz |
|---|---|
| `5h` e `7d` | Quanto **resta**, em %, na cota geral de 5 horas e na semanal. Um limite de um só modelo não aparece aqui |
| `balance` | Quanto resta do saldo pré-pago, em US$ |
| `null` | Sem número confiável agora. Nunca quer dizer zero |
| `state` | `fresh`: todos os números valem agora. `partial`: só os que aparecem. `unavailable`: nenhum |
| `expires_at` | Até quando os números valem |
| `collector` | `active`: o QuotaDesk está cuidando dos dados. `inactive`: não está, e nada deve ser usado |
| `account` | `confirmed`: conta do Codex conferida. `local_login`: a conta em uso na ferramenta, que o QuotaDesk não confere |

A resposta completa (`compact: false`) traz também a renovação de cada janela, a fonte e a hora da leitura.

### Peça uma leitura nova

O QuotaDesk atualiza os números sozinho. Quando a decisão depender do valor de agora, o agente pode pedir outra leitura na mesma chamada, com `refresh: true`. A resposta chega quando a leitura termina: em geral leva poucos segundos, e nunca mais de 30.

- Só são lidas de novo as contas medidas há mais de 1 minuto. Vários agentes pedindo ao mesmo tempo dividem a mesma leitura.
- `not_refreshed` lista as rotas que ficaram sem número novo. Nelas continua valendo o último, enquanto estiver na validade.

## Use para dividir o trabalho

Cole esta regra nas instruções dos seus agentes, como o `CLAUDE.md` ou o `AGENTS.md`:

```text
Antes de delegar uma tarefa ou trocar de modelo, chame quota_status com compact: true.
Se a tarefa for longa, use também refresh: true, para decidir com o número de agora.
Escolha só entre rotas com state "fresh" e com folga em 5h e em 7d.
Se um número vier null, ou se collector vier "inactive", trate a cota como desconhecida e avise.
A resposta mostra o saldo. Ela não autoriza gastar e não reserva cota.
```

Em scripts, a mesma consulta funciona sem agente:

```powershell
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --all --compact
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --allow codex:local,claude:local --json
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --all --compact --refresh
```

O código de saída é `0` quando todas as rotas pedidas estão atuais, `4` quando falta algum número e outro valor quando houve erro.

## Por quanto tempo cada número vale

| Conta | Validade |
|---|---|
| Codex | 3 minutos |
| Antigravity | 5 minutos |
| Claude | 10 minutos |
| OpenRouter | 20 minutos |

O QuotaDesk lê de novo antes de vencer, mesmo com o painel escondido na bandeja. Uma falha isolada não tira o número do ar. Se a ferramenta parar de responder, o número some da resposta em vez de ficar velho.

Quando uma cota renova, o número antigo sai na hora e o campo fica `null` até a ferramenta mostrar a cota nova. Costuma levar menos de um minuto.

## Mais de um computador

Cada computador lê as próprias contas, pelo próprio QuotaDesk. Na resposta completa, `environment_id` diz de qual deles veio a leitura. Dois computadores com a mesma conta mostram a mesma cota: não some os saldos. O QuotaDesk não reserva cota entre computadores.

## Se não funcionar

| O que aparece | O que fazer |
|---|---|
| `local_unavailable` | Ligue **Permitir consulta** em **Configurações › Contas** |
| `collector: "inactive"` | Abra o QuotaDesk. Se ele já estiver aberto, a aba Contas diz o que falta |
| `scope_denied` | A rota pedida não existe na sua configuração. Peça todas, sem `allow` |
| *A conta em uso não é a vinculada* | Clique em **Vincular esta conta** ou volte para a conta anterior no Codex |
| *Entre no Codex com sua conta do ChatGPT* | O Codex está sem login ou usa uma chave de API, que não tem essas cotas |
| *Sem leitura* no Claude, com número no cartão | O número é da linha de status ou do app Claude. Instale ou atualize o [Claude Code](connect-claude.md) |
| *Sem leitura* no Codex, com número no cartão | O Codex está recusando o uso do plano, mesmo com cota sobrando. Veja [Conectar o Codex](connect-codex.md) |
| *Não conectada* | Adicione ou ative a conta em **Configurações › Contas** |
| *Mais de uma conta ligada* | Deixe ligada só uma conta daquela ferramenta |
| O agente não encontra a ferramenta | Abra uma conversa nova depois de adicionar o servidor ou de atualizar o QuotaDesk |

## Privacidade

A resposta tem percentuais, saldo, horários e apelidos como `codex:local`. Não tem e-mail, chave, conversa nem projeto. O leitor consulta um arquivo local, não acessa a rede e não gasta cota. Quando um agente pede uma leitura nova, quem consulta a conta é o QuotaDesk, do mesmo jeito que já faz sozinho. Ao desligar **Permitir consulta**, os agentes param de receber números na hora. Veja [Privacidade](privacy.md).

Para tirar o servidor dos agentes:

```powershell
claude mcp remove quotadesk --scope user
codex mcp remove quotadesk
```
