# Conectar a OpenRouter

Faça login uma vez no navegador e o card mostra seu saldo, o gasto por dia e quando ele acaba.

**Mostra:** saldo em US$ (ou limite/consumo da chave), gasto por dia e previsão.

## Passo a passo

1. Abra **Configurações › Conexões › + Adicionar** (ou clique em **Conectar…** no menu `⋯` do card / menu da bandeja).
2. Entre na OpenRouter no navegador e autorize.
3. Volte ao QuotaDesk.

## De onde vêm os dados

O MCP oficial da OpenRouter (`mcp.openrouter.ai/mcp`). O token OAuth fica salvo no banco local `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3` criptografado com **Windows DPAPI**: só o seu usuário nesta máquina consegue lê-lo.

## Trocar de conta

Menu do card (`⋯`) › **Trocar conta…** ou **Configurações › Conexões › Gerenciar**. Ele esquece o login atual e abre o login no navegador.

## Se não aparecer

| Mensagem | O que fazer |
|---|---|
| *Conecte ou reautorize OpenRouter…* | O login expirou ou foi revogado. Conecte de novo. |
| *Não foi possível consultar o saldo do OpenRouter* | Falha de rede ou do serviço. O QuotaDesk tenta novamente e mantém a última leitura. |

## O login vale 7 dias

A OpenRouter não renova esse login sozinha: depois de uma semana, o card pede para conectar de novo (*Autorização expirada*). Escolha **Conectar OpenRouter** outra vez. A chave criada tem limite de US$ 0 de propósito: ela só serve para ler o saldo, nunca para gastar.

## Conta de organização e chaves pessoais

Se a chave for criada num workspace de organização em que você não é admin, a OpenRouter pode recusar o endpoint global de créditos (`get-credits`). Nesse caso, o QuotaDesk consulta automaticamente `get-current-key` no MCP oficial para ler o limite, o restante e o gasto da sua chave atual. Se mesmo assim não houver saldo acessível, o card orienta a conectar uma chave pessoal (`Default`) ou solicitar acesso de administrador na organização.

## Desconectar

Abra **Configurações › Conexões › Gerenciar** e clique em **Remover** na conexão da OpenRouter. Para revogar o acesso também do lado do serviço, remova a autorização no site da OpenRouter.
