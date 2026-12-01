# Conectar o Codex

Basta ter o Codex instalado e logado com a conta do ChatGPT: o card aparece sozinho.

**Mostra:** cotas de 5 horas e semanal do seu plano do ChatGPT, créditos de reset (`↻ N`) quando disponíveis e estado da sessão.

## Passo a passo

1. Instale o Codex: o CLI (`npm i -g @openai/codex`) ou o app desktop.
2. Faça login com a sua conta do ChatGPT (`codex login` no terminal, ou pelo app).
3. Abra o QuotaDesk. O card do Codex aparece sozinho.

## De onde vêm os dados

O QuotaDesk inicia `codex app-server` em segundo plano e pede só os limites da conta (`account/rateLimits/read`), incluindo janela de 5 horas, janela semanal e resets extras disponíveis na conta. A atividade vem apenas dos tipos de evento nos logs locais em `%USERPROFILE%\.codex\sessions` (comando, edição, raciocínio).

O conteúdo das mensagens não é lido, e nada é enviado ao modelo.

**Frequência:** acompanha o intervalo configurado em **Configurações › Dados** (15s, 30s ou 60s) e atualiza na hora com `F5` ou no menu do card. Se uma leitura falhar, o card mantém a última leitura marcada como desatualizada sem inventar valores.

## Se não aparecer

| Mensagem no card | O que fazer |
|---|---|
| *Codex CLI não encontrado.* | O QuotaDesk procura `codex.exe` no `PATH` e em `%LOCALAPPDATA%\OpenAI\Codex\bin`. Se estiver em outro lugar, defina a variável de ambiente `AI_MONITOR_CODEX_EXE` com o caminho completo do `codex.exe` e reabra o QuotaDesk. |
| *Nenhuma janela de cota disponível.* | Com login por chave de API não há cota de 5 horas ou semanal para mostrar. Entre com a conta do ChatGPT. |
| *Não foi possível ler os limites do Codex.* | Rode `codex` uma vez no terminal para conferir se o login está válido, depois clique em **Atualizar consumo** no menu do card (`⋯`). |

Para esconder o Codex se você não usa: **Configurações › Conexões**, desmarque o interruptor dele (ou use **Ocultar ferramenta** no menu `⋯`).
