# QuotaDesk para agentes · CLI, JSON e MCP local

**Proposta técnica · 20/12/2026 · base `9a864c2` · Windows e Tauri**

**Decisão proposta** — começar com uma CLI de leitura. O agente precisa saber quanta cota resta, de qual conta ela vem e quando a leitura foi feita. Um comando que devolve JSON já atende a essa necessidade. O MCP passa a valer a pena quando vários clientes precisarem descobrir as mesmas operações, validar parâmetros e reservar capacidade pelo mesmo contrato.

Os comandos, campos públicos e ferramentas a seguir são propostas. Os dados são fictícios. Nenhum exemplo concede autorização para consumir créditos.

## 1. O que já existe e onde mexer

| Código atual | Aproveitamento e limite |
|---|---|
| [codex.rs](../../../apps/desktop/src-tauri/src/codex.rs) | `QuotaSnapshot`, `QuotaWindow` e leitura via `account/rateLimits/read`. Preservar o instante da fonte e a distinção entre crédito de reset e limite de uso. |
| [claude.rs](../../../apps/desktop/src-tauri/src/claude.rs) e [antigravity.rs](../../../apps/desktop/src-tauri/src/antigravity.rs) | Leituras de status do Claude e do T3, grupos do Antigravity. Não misturar Claude direto com o grupo Claude/GPT de outra assinatura. |
| [opencode.rs](../../../apps/desktop/src-tauri/src/opencode.rs) e [mcp.rs](../../../apps/desktop/src-tauri/src/mcp.rs) | O primeiro trata janelas do OpenCode Go. O segundo já atua como **cliente** de serviços MCP. Para OpenRouter, separar saldo da conta, limite de chave e orçamento efetivo. |
| [provider_core.rs](../../../apps/desktop/src-tauri/src/provider_core.rs), [lib.rs](../../../apps/desktop/src-tauri/src/lib.rs) e [history.rs](../../../apps/desktop/src-tauri/src/history.rs) | Reutilizar controle de atualização e adaptadores. Os comandos Tauri atendem à interface. Histórico é evidência passada e não autoriza novas chamadas. |
| [main.rs](../../../apps/desktop/src-tauri/src/main.rs) | Em release o executável gráfico usa o subsistema Windows. Criar um binário de console separado, `quotadesk-cli.exe`, evitando colisão com o nome do aplicativo e abertura da janela. |

### Divisão de responsabilidades

```text
Adaptadores autorizados → núcleo Rust de cotas → dados normalizados
                                 │
                   ┌─────────────┼───────────────┐
                UI Tauri     CLI com JSON    MCP via stdio
                                 └───────┬───────┘
                                   Orquestrador
                            modelo, esforço e despacho
```

Extrair dos comandos Tauri uma camada Rust que possa rodar sem janela, bandeja ou WebView. CLI e MCP chamam a mesma camada. O servidor MCP futuro pode ser um subcomando do binário de console. Ele não precisa executar a CLI em um novo processo para cada ferramenta.

O QuotaDesk mede, normaliza e contabiliza compromissos. O orquestrador filtra projetos, máquinas, privacidade, modelos e custos. Ele escolhe o executor, confirma a identidade do revisor independente e pede autorização quando necessário. O QuotaDesk nunca envia prompts para medir consumo.

## 2. Primeira entrega · consulta em uma linha

**História de uso** — antes de delegar, o agente pede apenas as rotas elegíveis. Uma leitura recente deve funcionar mesmo com a janela do QuotaDesk fechada, sem interface, login, serviço residente ou geração de IA.

```powershell
quotadesk-cli quota --allow codex:work --json
quotadesk-cli quota --allow codex:work,claude:work --provider codex --compact
quotadesk-cli quota --allow codex:work --refresh --json
```

- `--allow` é obrigatório. Escreva `provedor:apelido` e, se houver múltiplos grupos, `provedor:apelido/grupo`. Rejeite a seleção inteira se houver ID ausente, desconhecido, ambíguo ou fora da lista autorizada para o cliente. Um filtro `--provider` só pode reduzir a seleção.
- A autorização vem das conexões liberadas pelo usuário para a integração local. Começar sem acesso. O argumento do agente não concede permissão. A listagem de contas mostra apenas apelidos já autorizados, sem consultar provedores. Não aceite caminhos, URLs, executáveis ou credenciais em argumentos de consulta.
- `--json` devolve o contrato completo. `--compact` implica JSON resumido. `--refresh` solicita nova leitura, respeitando limites e períodos de espera do provedor. A consulta normal reutiliza cache recente e tenta atualizar apenas se necessário.
- JSON em uma linha UTF-8 no stdout. Diagnóstico sanitizado no stderr. Código de saída `0` para leitura válida, inclusive se o saldo for zero, `2` para entrada inválida, `3` para escopo negado, `4` para leitura incompleta ou vencida e `5` para conflito ou indisponibilidade local. Erro devolve `{"v":1,"error":"scope_denied"}` ou código de motivo equivalente. Nenhuma saída de erro autoriza despacho.

### Exemplo completo de leitura

```json
{
  "v": 1,
  "routes": [{
    "id": "codex:work",
    "pool": "p1",
    "billing": "subscription",
    "source": "codex_app_server",
    "observed_at": "2026-12-20T15:00:00Z",
    "expires_at": "2026-12-20T15:01:00Z",
    "state": "fresh",
    "windows": [
      {"kind":"5h","left_pct":65,"resets_at":"2026-12-20T17:20:00Z"},
      {"kind":"7d","left_pct":82,"resets_at":"2026-12-23T14:00:00Z"}
    ],
    "held_pp": 0
  }]
}
```

### Mesma leitura em modo compacto

```json
{"v":1,"routes":{"codex:work":{"pool":"p1","billing":"subscription","5h":65,"7d":82,"held_pp":0,"expires_at":"2026-12-20T15:01:00Z","state":"fresh"}}}
```

O compacto serve à triagem. A reserva sempre usa internamente todas as janelas e restrições, inclusive mensais ou específicas por modelo. Para explicar uma recusa ou informar renovações, peça o completo. Exemplos compactos sem o grupo, o tipo de cobrança ou a validade podem induzir o agente a duplicar saldos ou usar dados antigos.

| Campo | Regra |
|---|---|
| `v`, `id`, `pool` | Versão do contrato, rota por apelido local e identificador opaco do saldo compartilhado. Rejeitar versão incompatível. Modelos e contas vinculados ao mesmo limite compartilham o grupo. Associação incerta impede reserva. |
| `billing` | `subscription`, `prepaid`, `api`, `free` ou `unknown`. Somente assinatura confirmada sem excedente pago está habilitada para reserva automática inicial. |
| `left_pct`, `held_pp` | Percentual restante de 0 a 100 e pontos percentuais comprometidos ainda não refletidos na medição. Se a fonte fornece percentual usado, calcular 100 menos usado. Não arredondar saldo para cima. |
| Instantes | UTC ISO 8601. Preservar a hora da fonte. Validade limitada pelo prazo da fonte, cache e próxima renovação aplicável. Uma janela que venceu requer nova leitura. |
| `state` | `fresh`, `stale`, `unavailable` ou `ambiguous`. Só `fresh` pode subsidiar reserva. Informação ausente é `null`. Distinguir ausência, janela desabilitada, zero e limite explicitamente ilimitado. |

Começar com cache de até 60 segundos, respeitando os adaptadores que exigem intervalos maiores. Se não puder atualizar com segurança, devolver indisponibilidade. Para um provedor que responde vários grupos, filtrar **antes de persistir e responder**. Reutilizar o cache somente no mesmo perfil, conexão e conjunto de grupos autorizado. Se a própria leitura conjunta for proibida, excluir a rota. Não guardar resposta bruta.

## 3. Segunda entrega · previsão e reservas

O modo de consulta nunca retém capacidade. Só o orquestrador autorizado pode pedir uma reserva local. Um resultado de previsão vale apenas para o instante da consulta.

```powershell
quotadesk-cli forecast --allow codex:work,claude:work --points 4 --json
quotadesk-cli reserve --allow codex:work --points 4 --request-id ensaio-17 --json
quotadesk-cli reservations --allow codex:work --json
quotadesk-cli release --ticket t17 --reason cancelled-unused --json
```

```json
{"v":1,"action":"reserved","selected":"codex:work","after_pct":61,"ticket":"t17"}
```

O exemplo de liberação pressupõe cancelamento antes do uso. Os identificadores são fictícios. Em produção, usar tickets opacos não previsíveis e vinculados ao solicitante. A lista exibe somente as reservas do próprio cliente autorizado.

1. Para cada limite aplicável, calcular `saldo restante − compromissos pendentes − custo máximo previsto`. Usar `--points` como limite superior positivo em pontos inteiros para cada janela, incluindo revisão, validação e margem. Sem estimativa defensável, recusar. Não inferir porcentagem de assinatura a partir do preço de API.
2. Excluir saldo atual ≤20%, projeção <20%, fonte vencida, cobrança incerta ou uso simultâneo externo sem coordenação. Entre as rotas restantes escolher a maior das menores projeções. Em empate, preservar a ordem solicitada. Não somar cotas compartilhadas.
3. Sem candidatas, retornar `stop_ask` com motivo e próxima renovação conhecida. A decisão de política é uma resposta válida, inclusive com código de saída 0. O agente exige `reserved` **e** ticket antes de despachar. Com 20% projetados a etapa cabe, mas a próxima fica suspensa ao atingir o piso.
4. Atualizar os dados fora da transação. Na gravação, usar uma [transação curta de escrita SQLite](https://www.sqlite.org/lang_transaction.html) compartilhada pela CLI e pelo MCP. Revalidar prazo e versão da leitura, recalcular compromissos e inserir o ticket atomicamente. Em disputa, repetir de forma limitada ou bloquear. Um reenvio com mesmo solicitante e `request-id` devolve o mesmo resultado. Recusar o mesmo ID com argumentos diferentes.
5. Liberar imediatamente em cancelamento comprovadamente sem uso. Após consumo, manter pendente até confirmar contabilização na fonte. Sem prova, exigir conciliação. Não liberar por tempo decorrido. Reinício, desconexão e repetição da liberação não podem duplicar crédito disponível.

**Limite da garantia** — a reserva coordena os clientes locais que usam este mecanismo. Ela não limita automaticamente o serviço externo, a sessão principal já em andamento ou outra máquina. Se um orçamento for comum a dois PCs, coordenar manualmente ou suspender. Não adicionar sincronização, telemetria ou servidor de rede nesta entrega.

### Créditos financeiros

```json
{"v":1,"id":"openrouter:work","billing":"prepaid","currency":"USD","balance":"8.75","key_remaining":"3.00","effective_remaining":null,"automatic_spend":false}
```

Dinheiro usa valores decimais exatos em texto e moeda explícita. Quando disponíveis, extrair números diretamente da resposta validada do adaptador, sem interpretar a string visual `amount`. Saldo de conta, limite de chave, orçamento e custo histórico são grandezas diferentes. Não somar. Um modelo acessado pelo OpenCode pode consumir o mesmo saldo do OpenRouter.

A autorização para usar parte da reserva não libera crédito pago. Para gasto novo, solicitar autorização específica de tarefa, provedor, valor máximo e validade. A primeira versão não executa cobranças, recargas, resets nem mudanças de plano. Não habilitar nenhuma rota paga por falha de uma assinatura.

## 4. Terceira entrega · servidor MCP local

Iniciar sob demanda com `quotadesk-cli mcp --stdio`. Usar um SDK compatível com a versão suportada pelo cliente. Em [stdio](https://modelcontextprotocol.io/specification/latest/basic/transports), reservar stdout ao protocolo. Aplicar as regras de [compatibilidade de versões](https://modelcontextprotocol.io/specification/latest/basic/lifecycle) e testar com o T3 de destino. Não abrir porta, instalar serviço nem reutilizar o fluxo OAuth dos clientes remotos como autorização dos agentes.

Cada [ferramenta MCP](https://modelcontextprotocol.io/specification/latest/server/tools) recebe esquema de entrada e de saída, rejeita propriedades desconhecidas e usa o contrato v1. A permissão inicial é de leitura. Habilitar as duas operações de reserva separadamente, somente após os testes de concorrência. No T3, usar o mecanismo próprio de registro de MCP. Nada é registrado por este documento.

| Ferramenta | Entradas | Resultado principal |
|---|---|---|
| `quota_status` | `allow[]`, `compact?`, `refresh?` | Rotas, janelas, validade e pontos retidos |
| `quota_accounts` | `provider?` | Apelidos previamente autorizados e tipo de cobrança |
| `quota_models` | `allow[]` | IDs confirmados, grupos e variantes conhecidas. Catálogo não comprova acesso |
| `quota_forecast` | `allow[]`, `points` | Projeção e motivos de exclusão, sem ticket |
| `quota_reserve` | `allow[]`, `points`, `request_id` | `reserved` com ticket ou `stop_ask` |
| `quota_release` | `ticket`, `reason` | `released` ou `pending` após validar titularidade e uso |
| `quota_renewals` | `allow[]` | Próxima reposição por janela, com precisão da fonte |
| `quota_budget` | `allow[]` | Valores monetários autorizados para consulta, sem permissão de gasto |

Exemplo de argumentos para `quota_status` no T3, omitindo o envelope de transporte.

```json
{"allow":["codex:work"],"compact":true,"refresh":false}
```

Não expor e-mails, chaves, identificadores brutos, caminhos do perfil, conteúdo de sessão ou payloads dos provedores. Os agentes nunca acessam diretamente o banco privado do aplicativo. Compartilhar apenas resultados normalizados necessários. Sem autenticação ou permissão suficiente, retornar erro sanitizado e não abrir login automaticamente.

## 5. Entregas e aceite

| Etapa | Implementação | Evidência exigida antes de avançar |
|---|---|---|
| 1A | Binário de console e fonte sintética, contrato JSON e filtros de escopo | Mesmo resultado em JSON completo e compacto. Nenhuma janela, chamada paga, leitura de credenciais externas ou saída extra no stdout |
| 1B | Codex real e depois Claude, Antigravity e OpenCode Go, um por vez | Comparação por conta, grupo, janelas e instante. Fonte vencida ou perfil divergente bloqueia seleção. Cache quente não chama provedor |
| 2 | Previsão, reservas locais e conciliação | Testes de limites, dois processos concorrentes, reenvio, recuperação após reinício e liberação por titular |
| 3 | MCP stdio, leitura antes de escrita | Descoberta e chamada num cliente compatível. Mesmos dados, erros e decisões da CLI. Negação de escopo e de gasto confirmada |
| 4 | Migração do script local, opcional | Comparação em modo de leitura, sem dupla reserva. Validar retomada e reversão antes de retirar o caminho anterior |

**Casos mínimos de regressão**

- 98% em 5 horas e 1% na semana bloqueiam. Com 23%, custo 3 admite a etapa e custo 4 recusa.
- Duas solicitações na mesma cota de 28%, uma de 5 e outra de 4, não podem ser ambas aceitas.
- Se um grupo foi autorizado e o provedor retornou dois, só o autorizado pode aparecer no cache e no resultado. Nova combinação força nova leitura.
- Consulta sem escopo válido não aciona fontes. Chave sem limite não significa dinheiro ilimitado. Nenhuma assinatura elegível resulta em pausa, mesmo com USD disponíveis.
- Um ticket usado não é liberado antes da contabilização. O mesmo pedido repetido não cria outro ticket. O cliente B não consegue liberar reservas do A.

### Migração do fluxo existente

Manter `quota-check.ps1` independente até validar a paridade. A introdução da CLI começa em modo de comparação, sem escrita no livro de reservas. Mapear os aliases locais para os IDs de rota explicitamente. Nunca copiar caches, credenciais ou tickets de outra máquina. No corte, suspender novos despachos, conciliar as reservas do sistema antigo e escolher **uma única autoridade** de reservas. Para reverter, fazer o processo inverso. Na dúvida, bloquear a troca.

### Primeiro pedido para o agente implementador

> Implemente apenas a etapa 1A na base Tauri do QuotaDesk. Leia as instruções da raiz e de apps/desktop. Crie o binário de console e uma fonte sintética isolada para testes. Entregue os modos completo e compacto, validação de escopo, uma linha JSON, tratamento de erros e testes que comprovem ausência de chamadas externas. Preserve o aplicativo gráfico. Não registre MCP, não leia contas reais e não habilite reservas ou cobranças. Documente como compilar e testar no Windows. Solicite revisão por outro modelo com evidência por critério. Exija pelo menos 9/10 em cada obrigatório e nenhum bloqueio crítico.
