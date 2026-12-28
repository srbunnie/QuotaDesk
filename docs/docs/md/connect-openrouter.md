# Conectar a OpenRouter

Faça login uma vez no navegador e o card mostra seu saldo, o gasto por dia e quando ele acaba.

**Mostra:** saldo em US$ (ou limite/consumo da chave), gasto por dia e previsão.

## Passo a passo

1. Abra **Configurações › Contas**. Se o OpenRouter não estiver na lista, clique em **+ Adicionar conta**. Depois, clique em **Conectar**.
2. Entre na OpenRouter no navegador e autorize.
3. Volte ao QuotaDesk.

## De onde vêm os dados

O MCP oficial da OpenRouter (`mcp.openrouter.ai/mcp`). O token OAuth fica salvo no banco local `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3` criptografado com **Windows DPAPI**: só o seu usuário nesta máquina consegue lê-lo.

## Trocar de conta

Em **Configurações › Contas**, clique em **Mais opções** na linha da conta e escolha **Trocar conta**. O login atual é esquecido e o navegador abre de novo.

## Se não aparecer

| Mensagem | O que fazer |
|---|---|
| *Login vencido* | O login passou dos 7 dias ou foi revogado. Clique em **Reconectar**. |
| *Não foi possível falar com o OpenRouter* | Falha de rede ou do serviço. O QuotaDesk tenta de novo sozinho e mantém a última leitura, marcada como desatualizada. |

## O login vale 7 dias

A OpenRouter não renova esse login sozinha: depois de uma semana, a conta aparece como *Login vencido*. Clique em **Reconectar** em **Configurações › Contas**. A chave criada tem limite de US$ 0 de propósito: ela só serve para ler o saldo, nunca para gastar.

## Conta de organização e chaves pessoais

Se sua organização restringe o acesso ao saldo de créditos, o cartão mostra a leitura como indisponível. Confira suas permissões de workspace na OpenRouter.

## Desconectar

Em **Configurações › Contas**, clique em **Mais opções** na linha da conta e escolha **Remover conta**. Para revogar o acesso também do lado do serviço, remova a autorização no site da OpenRouter.
