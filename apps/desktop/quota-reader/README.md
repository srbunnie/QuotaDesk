# Cotas do QuotaDesk para agentes

O acesso é opcional e começa desligado. O QuotaDesk mantém as leituras no perfil local. A CLI ao lado do aplicativo consulta esse perfil sem rede, credenciais ou subprocessos.

## Consultar

```powershell
quotadesk-cli quota --all --json
quotadesk-cli quota --allow codex:local,claude:local --compact
quotadesk-cli quota --all --compact --refresh
quotadesk-cli mcp --stdio
```

O MCP oferece a ferramenta `quota_status`. Envie `allow` para escolher de 1 a 64 rotas distintas. Omita o campo para ler todas as rotas autorizadas. `compact: true` seleciona a mesma projeção de `--compact`, e `refresh: true` equivale a `--refresh`. A ferramenta devolve o mesmo JSON como dados estruturados e como texto.

| Rota padrão | Medida | Nova leitura | Validade máxima |
| --- | --- | --- | --- |
| `codex:local` | Assinatura, percentual restante em 5 h e 7 d | 60 s | 180 s |
| `claude:local` | Assinatura, percentual restante em 5 h e 7 d | 300 s | 600 s |
| `antigravity:local/gemini` | Grupo Gemini, percentual restante em 5 h e 7 d | 120 s | 300 s |
| `antigravity:local/claude-gpt` | Grupo Claude e GPT, percentual restante em 5 h e 7 d | 120 s | 300 s |
| `openrouter:local` | Saldo pré-pago de `balance` em USD | 600 s | 1200 s |

A validade começa em `observed_at` e termina antes se houver renovação. Dentro dela a janela está `fresh`, mesmo que uma consulta posterior tenha falhado. Depois dela vira `stale`, com o valor e a data originais. A nova leitura começa pela idade do número publicado e deixa folga para uma falha sem que ele vença, ou para duas seguidas no Antigravity. Depois de uma suspensão ou de uma troca de conta, ela começa na hora. Depois de uma renovação, o serviço ainda responde por alguns segundos com a janela que acabou: o Codex e o Gemini levaram de 20 a 30. Por isso a leitura se repete a cada 15 s, por até 2 minutos, e depois a cada 60 s, até a janela nova aparecer. Enquanto isso ela fica `stale`, com `reset_at` no passado. Passados 10 minutos, a conta pode não ter mais essa janela: ela vira `unknown` e o ritmo volta ao normal. `unknown`, `unavailable`, `disabled` e `ambiguous` indicam janelas sem valor. A rota resume as janelas: `fresh` quando todas estão atuais, `partial` quando só algumas estão e `unavailable` quando nenhuma está.

### Leitura a pedido

`--refresh` pede números medidos há menos de 60 s. Para cada provedor que não tem um, o leitor cria um arquivo vazio na pasta do perfil (`refresh-codex`, `refresh-claude`, `refresh-antigravity` ou `refresh-openrouter`) e espera ele sumir, por no máximo 30 s. O aplicativo procura esses arquivos a cada 2 s. Ele lê o provedor, se não o consultou nos últimos 60 s, e apaga o arquivo quando a leitura termina, com ou sem sucesso. Uma leitura que já estiver em andamento serve para todos os que pediram. Sem o aplicativo, ninguém espera.

A resposta ganha `not_refreshed`, com as rotas ligadas que continuam sem uma medida dos últimos 60 s. O estado, a validade e o código de saída seguem as mesmas regras de uma consulta comum.

### Resposta

No formato compacto só aparecem números atuais. Qualquer outra janela vale `null`, e `expires_at` é o menor vencimento entre as atuais. A versão completa traz o estado de cada janela.

`account: confirmed` indica que o Codex confirmou a conta vinculada. `local_login` é a conta em uso na ferramenta neste computador, sem conferência: se o login mudar, o número passa a ser o da outra conta.

Dois números ficam de fora, e a janela responde `unknown`. Um é o percentual em uso sem hora de renovação, porque nada diria quando ele deixa de valer. O outro é o das janelas do Codex enquanto ele recusa o uso do plano com cota sobrando (`ordinaryUsageAllowed: false`), como em um limite do workspace.

| Saída da CLI | Significado |
| --- | --- |
| `0` | Todas as rotas estão atuais |
| `2` | `invalid_input` |
| `3` | `scope_denied` |
| `4` | A consulta respondeu, com pelo menos uma rota parcial ou indisponível |
| `5` | `invalid_snapshot` ou `local_unavailable` |

Erros têm a forma `{"v":1,"error":"scope_denied"}`. Nenhuma resposta autoriza despachar trabalho ou gastar. A saída completa mantém `dispatch_authorized: false`.

## Perfil local

No Windows, a pasta é `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quota-reader`. O `access.json` tem `v: 1`, `domain_id`, `environment_id` e `allowed_routes`. A configuração pode incluir `codex_account` com `route`, `salt` e `email_sha256`. O QuotaDesk vincula a conta ChatGPT em uso no Codex, de qualquer plano, e guarda somente o resumo do e-mail com sal. Um login por chave de API não tem essas cotas e fica sem vínculo. No mesmo e-mail, trocar de workspace faz a rota seguir o workspace em uso. Os apelidos identificam as rotas na configuração, sem revelar contas. Dois apelidos do mesmo provedor e grupo tornam as rotas ambíguas. Desativar salva a configuração em `access-off.json`, e toda consulta passa a responder `local_unavailable`.

O QuotaDesk regrava todo o `snapshot.json` a partir da memória e mantém `snapshot.lock` enquanto responde pelo conteúdo. Só um aplicativo publica por vez: `publisher.lock` fica com o primeiro até ele fechar. Com o app fechado ou após falha de publicação, `collector: inactive` acompanha rotas indisponíveis. O leitor confere a trava entre duas leituras iguais do arquivo. Use a CLI ou o MCP para consultar, porque o JSON sozinho pode conter uma leitura antiga.

A cota do Claude usa a consulta oficial /usage quando a versão instalada é compatível. Sem uma resposta válida, vale o cache do T3 Code, se estiver ligado. As outras fontes do cartão não são publicadas: a linha de status de uma sessão parada repete um número antigo com a hora atual, e o histórico do app Claude pode ser de outra conta e não informa renovações. [Notas da versão do Claude Agent SDK](https://github.com/anthropics/claude-agent-sdk-typescript/releases/tag/v0.3.273).

## Mudanças no contrato

O disco agora usa `snapshot.json` v2. A CLI anterior recusa v2 e esta CLI recusa v1. A autorização e as duas projeções continuam v1. A trava vale para todas as rotas. As marcas e a trava antigas do Codex já não participam da leitura. A validade depende do provedor e da medição original. `QUOTADESK_IDENTIFIER` é uma opção de compilação para perfis isolados de teste.

A consulta normal lê o último arquivo confirmado pelo app em execução. A janela do QuotaDesk pode ficar oculta. Os argumentos são `--allow` ou `--all`, depois `--json` ou `--compact` e, se for o caso, `--refresh` no fim. Catálogo, projeção de demanda e reservas ficam fora dessa interface.
