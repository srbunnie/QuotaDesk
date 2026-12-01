# Conectar a Magnific

Faça login uma vez no navegador e o card Criativos passa a mostrar seu saldo de créditos.

**Mostra:** saldo de créditos, quanto você gasta por dia e quando o saldo acaba nesse ritmo. Aparece no card **Criativos**.

## Passo a passo

1. Abra **Configurações › Conexões › + Adicionar** (ou clique em **Conectar…** no menu `⋯` do card / menu da bandeja).
2. O navegador abre o login oficial da Magnific. Entre e autorize o acesso.
3. Volte ao QuotaDesk. O saldo aparece em alguns segundos.

## De onde vêm os dados

O MCP oficial da Magnific (`mcp.magnific.com`), só com ferramentas de leitura de saldo. O token OAuth fica salvo no banco local `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3` criptografado com **Windows DPAPI**: só o seu usuário nesta máquina consegue abri-lo.

## Trocar de conta

Menu do card (`⋯`) › **Trocar conta…** ou **Configurações › Conexões › Gerenciar**. Ele esquece o login atual e abre o login no navegador. Se o navegador entrar direto na mesma conta, saia dela no site da Magnific antes.

## Se não aparecer

| Mensagem | O que fazer |
|---|---|
| *Conecte ou reautorize Magnific…* | O login expirou ou foi revogado. Conecte novamente em **Conexões** ou no menu do card. |
| *Não foi possível consultar os créditos do Magnific…* | Falha de rede ou do serviço. O card mantém a última leitura marcada como desatualizada. |

## Desconectar

Abra **Configurações › Conexões › Gerenciar** e clique em **Remover** na conexão da Magnific (apaga a credencial DPAPI do banco local). Para revogar também do lado do serviço, remova a autorização nas configurações da sua conta Magnific.
