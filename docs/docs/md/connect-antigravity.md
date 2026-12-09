# Conectar o Antigravity

Abra o Antigravity e pronto: a cota aparece sozinha enquanto ele está aberto.

**Mostra:** cota por grupo de modelos (por exemplo Gemini, e Claude e GPT).

## Passo a passo

1. Abra o Google Antigravity e entre na sua conta.
2. Pronto. O QuotaDesk encontra o servidor local do Antigravity e lê a cota e o estado a cada minuto (com o Antigravity fechado, tenta de novo a cada 30 segundos).

Para ver outro grupo de modelos no card, use o menu do card › **Próximo grupo / modelo**.

## De onde vêm os dados

O QuotaDesk só aceita o servidor local do próprio Antigravity: o processo `language_server` da pasta de instalação (versões antigas) ou o `agy.exe` em `%USERPROFILE%\.gemini\bin` (o Antigravity IDE atual). Só conversa com ele pelo `127.0.0.1`. O token dessa sessão local fica na memória e nunca é gravado.

No macOS, o QuotaDesk procura o `language_server` de `Antigravity.app` (em `/Applications` ou `~/Applications`) ou o `agy` em `~/.gemini/bin` com o `ps` do sistema, e as portas em que ele escuta no `127.0.0.1` com o `lsof`. Os arquivos de descoberta da seção abaixo ficam em `~/.gemini/antigravity/daemon/`.

Quando há mais de um grupo de modelos, o card passa sozinho a mostrar o grupo cujo uso acabou de subir, a não ser que você tenha escolhido um grupo na mão nos últimos 30 minutos. A nota do card lista todos os grupos, por exemplo *Gemini 37% · Claude e GPT 0%*. Se uma conta não tem janela de 5 horas, use o menu do card › **Janelas visíveis** para esconder a linha.

## Antigravity 2.34 ou mais novo

A partir da versão 2.34, o Antigravity deixou de mostrar o token da sessão local na linha de comando do `language_server.exe`. Agora o app o entrega ao servidor em sigilo, pela entrada padrão (`--read_host_bridge_token_from_stdin`). Sem o token, o servidor local recusa a consulta (HTTP 401). A mudança quebrou vários monitores de cota ao mesmo tempo, e não houve anúncio do Google.

O próprio Antigravity grava um **arquivo de descoberta** para cada servidor aberto:

```
%USERPROFILE%\.gemini\antigravity\daemon\hub_<porta>.json
%USERPROFILE%\.gemini\antigravity\daemon\ls_<id>.json
```

Ele traz o processo (`pid`), as portas locais e o token da sessão. O QuotaDesk lê esses arquivos assim:

- só aceita o arquivo cujo `pid` é o `language_server` do Antigravity aberto agora, e cuja porta é uma que esse processo está ouvindo. A pasta acumula arquivos de sessões encerradas, e eles são ignorados;
- consulta apenas `127.0.0.1`, com os mesmos pedidos de leitura de cota de antes;
- mantém o token só na memória e o apaga depois de cada consulta. Ele nunca é gravado, copiado nem registrado em log;
- não lê a entrada padrão do processo nem a memória do Antigravity.

> **⚠️ Aviso:** o arquivo `hub_<porta>.json` **não é documentado** pelo Google. Ele pode mudar de lugar, de formato ou deixar de existir em qualquer atualização do Antigravity. Esse arquivo contém o token da sessão local do Antigravity: o QuotaDesk o usa só para ler a cota em `127.0.0.1`.
>
> - Se o servidor local não informar a cota, no Windows o QuotaDesk tenta `agy usage --json` com a CLI oficial em `%USERPROFILE%\.gemini\bin`. Use a versão 1.5.22 ou mais recente e entre na conta Google que deseja acompanhar. A CLI informa cotas e renovações, mas não o estado de atividade.
> - Quando nenhuma fonte responder, o card mostra a indisponibilidade da leitura.
> - Se você já tinha uma leitura, ela continua no card, marcada como antiga.
> - A forma oficial de ver a cota continua sendo a tela **Configurações** do Antigravity ou o comando `/usage` (ou `/quota`) no `agy`.

## Se não aparecer

| Mensagem | O que fazer |
|---|---|
| *Abra o Antigravity para consultar a cota.* | Ele está fechado ou ainda iniciando. Abra o Antigravity e espere alguns segundos. |
| *Antigravity aberto · servidor local não encontrado* | O Antigravity 2.34 ou mais novo está aberto, mas o arquivo de descoberta não existe. Feche e abra o Antigravity. Se continuar, a versão instalada mudou o formato: consulte a cota nas Configurações do Antigravity. |

Com o Antigravity fechado, o card mostra a última leitura marcada como antiga.
