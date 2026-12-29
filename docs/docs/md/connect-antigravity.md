# Conectar o Antigravity

No Windows, o QuotaDesk lê cotas por grupo de modelos pela CLI oficial do Antigravity, usando seu login existente.

## No Windows

1. Entre na CLI do Antigravity e confira se `agy usage --json` retorna os limites.
2. No QuotaDesk, abra **Configurações › Contas**. Se o Antigravity não estiver na lista, clique em **+ Adicionar conta**. Depois, clique em **Verificar agora**.

Use **Próximo grupo / modelo** no menu do cartão para alternar entre os grupos disponíveis.

## Quando a leitura estiver indisponível

O QuotaDesk procura `agy.exe` em `%LOCALAPPDATA%\agy\bin`, a pasta do instalador oficial, e depois em `%USERPROFILE%\.gemini\bin`, das versões antigas. Confira o login na CLI e o resultado do comando. Depois, clique em **Tentar novamente** no cartão. Quando a consulta falha, a última leitura válida aparece como desatualizada.
