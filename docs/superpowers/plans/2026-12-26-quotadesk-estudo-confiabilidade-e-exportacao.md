# QuotaDesk · Continuidade e leitura de cotas por agentes

Estudo técnico de 26/12/2026. A análise inclui a `main` `8072949`, a variante local `5b4ece4` com correções em validação e os planos de [CLI e MCP](2026-12-20-quotadesk-cli-mcp.md) e [orquestração entre computadores](2026-12-21-quotadesk-orquestracao-multicomputador.md). Dois subagentes examinaram a continuidade dos adaptadores e o acesso por agentes. As fontes públicas consultadas estão ligadas na matriz. A leitura de código usou o dev-HOME. Validações em contas reais, macOS, Linux e Turing física ficam pendentes.

## Decisão

Centralizar a coleta num coordenador local e publicar uma projeção versionada com validade **por janela**. Arquivo, CLI, MCP e interface devem apresentar o mesmo saldo observado e a mesma procedência. Consultar essa projeção continua possível quando o processo coletor sai do ar. A última amostra pode ser exibida com a idade e a causa da falha. A autorização de um despacho exige leitura vigente para cada limite aplicável e identidade confirmada da conta que debitará o uso.

A CLI e o MCP da primeira fase são somente leitura. O modo padrão é offline inclusive com cache vencido. A atualização explícita fica para uma fase posterior, separada da consulta e sujeita ao mesmo coordenador e às mesmas permissões da interface. Esta decisão substitui a ideia de consultar o provedor automaticamente quando o leitor encontra cache velho.

## O que já funciona e o que falta

| Componente | Estado observado | Efeito e decisão |
| --- | --- | --- |
| **Coleta com painel oculto** | A mudança local em `lib.rs` consulta, a cada dois minutos, as assinaturas ativas de Codex e Claude exibidas no painel. Os outros provedores e os medidores da bandeja ficam fora desse ciclo. | Melhora a continuidade das assinaturas enquanto o processo roda. A disponibilidade da bandeja e o comportamento após suspensão e retomada ainda exigem teste nativo. |
| **Codex** | `codex.rs` usa App Server stdio, timeout e cache. Retém janelas anteriores com marca de desatualização e distingue janelas parciais e zero. `RefreshGate` limita a sobreposição; falta comprovar liberação e recuperação no cancelamento. | Reutilizar o gate onde preservar essas garantias e testar formato por grupo, identidade, cancelamento e recuperação após falha. |
| **Claude** | `claude.rs` combina status line, histórico local e, opcionalmente, leitura T3. O cache em si continua disponível mesmo quando a origem parou de publicar amostras. | Dar preferência à status line autorizada. Estados e instantes precisam ser por janela e fonte. Separar a assinatura de relatórios de API. Os formatos internos e o cache T3 exigem confirmação de suporte antes de valerem para despacho. |
| **Antigravity** | `antigravity.rs` chama a CLI só no Windows e procura apenas uma localização legada. Leituras forçadas podem competir, e diferentes falhas aparecem com a mesma mensagem. | Detectar a instalação oficial por plataforma. Serializar consultas da mesma conexão, preservar o último dado válido e diferenciar ausência de CLI, login, schema e timeout. |
| **OpenRouter** | `mcp.rs` é cliente do MCP remoto. O patch local mantém a indicação de desatualização no cache após erro. A reserva em voo ainda usa verificações separadas e o agregado compartilha erros entre conexões. | Tornar a aquisição atômica com liberação mesmo se cancelada. Isolar renovação de OAuth e erros por conta. Tratar saldo, limite da chave e eventual gasto como dimensões distintas. |
| **Histórico e acesso por agentes** | `history.rs` amostra e grava em SQLite em segundo plano. Erros de escrita podem criar lacunas. Os planos descrevem a CLI e o MCP servidor. | Preservar histórico amostrado para consulta retrospectiva. Criar projeção recente por conexão e janela e registrar intervalos sem coleta. A exportação atômica, a CLI dedicada e o MCP servidor continuam a implementar. |

Os testes locais de interface e empacotamento usam dados fictícios. Resultados daquela suíte comprovam comportamento nas fixtures, enquanto a leitura Rust e os testes nativos do ciclo do aplicativo são evidências distintas.

## Matriz de fontes e termos

A classificação avalia a superfície técnica encontrada. O tipo de conta, o plano, a região e as condições aceitas pelo titular delimitam o acesso efetivo. Quando a documentação de integração e os termos gerais não resolvem o caso, a integração fica em validação até haver autorização para o uso pretendido.

| Provedor | Fonte e condição de uso | Decisão |
| --- | --- | --- |
| **OpenAI Codex** | O App Server documenta `account/rateLimits/read` e a notificação `account/rateLimits/updated`. Conferir os termos aplicáveis à conta pessoal ou à organização antes de ampliar a automação ou a redistribuição de dados. [App Server](https://developers.openai.com/codex/app-server), [termos pessoais](https://openai.com/policies/terms-of-use/), [acordo comercial](https://openai.com/policies/services-agreement/) | Usar a interface oficial de leitura com a conta autorizada e validar as janelas, inclusive grupos de modelo. Excluir operações de consumo de reset, prompts, recarga ou exportação de credenciais. |
| **Anthropic Claude** | A status line documenta os campos de uso e reset quando disponíveis após uma resposta, conforme plano. A API de uso e custo é uma superfície organizacional distinta, atualmente com uma variante Analytics em beta indicada para novas integrações. [Status line](https://code.claude.com/docs/en/statusline), [uso e custo](https://platform.claude.com/docs/en/manage-claude/usage-cost-api), [centro legal](https://www.anthropic.com/legal) | Preferir status line com consentimento e conservar somente as métricas necessárias. Enquanto a fonte não publicar, marcar a última amostra como antiga no prazo configurado. API opt-in com credencial própria e escopo documentado. Relatório de uso e custo permanece separado do saldo de assinatura. |
| **Google Antigravity** | A documentação prevê `agy usage --json` para cotas da sessão oficial. O instalador documenta `%LOCALAPPDATA%\agy\bin` no Windows e `~/.local/bin/agy` no macOS e Linux. Sessões com chave Gemini têm medição distinta. [Planos e cotas](https://antigravity.google/docs/plans/), [instalação da CLI](https://antigravity.google/docs/cli/getting-started/), [termos adicionais](https://antigravity.google/terms/) | Prioridade para o próximo adaptador. Localizar executável oficial, validar suporte ao comando, consultar com timeout e login já autorizado e separar grupos de modelos. A configuração atual e a árvore integrada precisam de teste por plataforma antes da liberação. |
| **OpenRouter** | A ferramenta oficial `get-credits` lê saldo da conta mediante OAuth. A API oficial de créditos impõe permissões adicionais para organizações. Os termos vedam contornar limites. [MCP oficial](https://www.openrouter.ai/docs/guides/overview/mcp-server), [API de créditos](https://www.openrouter.ai/docs/api/api-reference/credits/get-remaining-credits), [termos](https://openrouter.ai/terms) | Manter somente o método de saldo autorizado. Expiração ou revogação exige reconexão explícita. Um saldo em créditos não autoriza geração, recarga ou excedente. |
| **OpenCode Go** | `GET /inference/go/v1/usage` é documentado para exibir uso em clientes próprios, com chave elegível da assinatura. Retorna medidores de 5 horas, semana e mês. [Documentação de Go](https://opencode.ai/docs/console/go/#usage), [termos](https://opencode.ai/legal/terms-of-service) | Existe uma rota para reavaliação da pausa. Implementar posteriormente um adaptador novo de leitura com chave fornecida de modo explícito e destino fixo. Tratar 401/403 como falta de autenticação ou direito ao plano. Excluir descoberta de chaves, excedente e demais endpoints. |
| **Cursor** | Há uma Admin API documentada para dados, uso e custo de equipes. Seu objeto é distinto da cota pessoal. [Admin API](https://cursor.com/docs/account/teams/admin-api), [termos](https://cursor.com/terms-of-service) | Manter leitor de sessão pessoal pausado. Um eventual adaptador de equipe exige conexão nova, credencial autorizada de menor privilégio e revisão do plano. |
| **Kimi Code** | As diretrizes destinam a assinatura à modalidade interativa e restringem automação não interativa. A compatibilidade com clientes de código não define uma interface de consulta em segundo plano. [Diretrizes do Kimi Code](https://www.kimi.com/en/help/kimi-code/community-guidelines) | Manter pausado até existir uma interface e permissão específicas para essa leitura. |
| **Magnific** | Há MCP oficial. Os termos de API vedam usar MCP ou OAuth para substituir ou contornar requisitos da API. [Documentação MCP](https://www.magnific.com/ai/docs/magnific-mcp), [termos de API](https://www.magnific.com/legal/api-services) | Manter pausado para monitoramento automático até confirmar a modalidade, o método somente leitura e o escopo aplicável. |
| **Figma** | A API pública de status é documentada para acesso programático e informa saúde do serviço. [Status API](https://status.figma.com/api) | Exibir como saúde pública separada. O status fica fora das cotas pessoais e das decisões de despacho. |

A política comum limita cada conexão a métodos de leitura documentados, hosts e comandos autorizados e aos dados necessários. Ativação e revogação ocorrem por conexão. Suspender novas tentativas em caso de credencial revogada, escopo insuficiente ou mudança incompatível até o evento apropriado de recuperação. Excluir sessões privadas de outros aplicativos, scraping, tráfego de geração para medir cota, requisições de compra e trocas de conta para contornar limites.

No cadastro, o adaptador vincula a fonte à conta ou organização autorizada usando uma identidade verificável da superfície oficial e registra um ID local opaco. Quando o adaptador dispõe apenas de percentuais ou apelidos, o painel pode mostrar a observação no escopo em que foi autorizada, mas a rota permanece `ambiguous` para despacho automatizado. Troca de conta, organização, credencial ou perfil invalida o vínculo e a projeção da conexão até nova confirmação.

## Continuidade e recuperação

1. Um executante por perfil consulta as conexões ativas. Cada fonte tem intervalo, prazo e cooldown próprios. Requisições simultâneas pelo painel ou por consumidores locais compartilham o trabalho em voo; a exclusão do concorrente é atômica. Uma operação cancelada libera o bloqueio e não sobrescreve uma amostra mais recente.
2. Usar timeout limitado, espera progressiva e dispersão dos horários de retomada. Quando a fonte informa `Retry-After`, respeitar esse mínimo. Depois de pausa do sistema ou queda de rede, descartar ciclos atrasados; a primeira consulta segue o próximo prazo elegível, sem rajada de chamadas acumuladas.
3. Separar o instante da última tentativa, a hora da amostra e, quando disponível, a hora publicada pela fonte. O coordenador configura TTL e idade máxima da fonte por adaptador e tipo de janela. O vencimento efetivo é o menor entre `observed_at + TTL`, o reset conhecido e `source_updated_at + idade máxima da fonte` quando aplicáveis. Passar do reset torna a amostra antiga até chegar uma nova leitura oficial. Uma janela antiga permanece visível com seu horário. Uma falha em uma conta não muda a validade das demais.
4. Ao reiniciar, restaurar somente a projeção íntegra do mesmo perfil e recalcular validade. Manter somente a última medição sanitizada por conexão e janela na projeção; invalide-a quando o vínculo mudar ou a conexão for removida. Para o histórico amostrado do perfil, use como ponto de partida a retenção local atual de 90 dias, com separação por conexão antes da exportação. Em falha SQLite, manter estado diagnóstico distinguível de quota esgotada. Filas de histórico são limitadas; erro de escrita e lacuna geram eventos locais sanitizados. Se o app for encerrado, a coleta para e a validade anteriormente observada continua correndo.

O aceite mede disponibilidade da **consulta local** e disponibilidade do **saldo vigente** separadamente. Também mede idade por janela, tempo até primeira amostra válida após retomada, lacunas, taxa de falha, respostas limitadas e duplicações de coleta. Os prazos operacionais de cada provedor devem ser ajustados com evidência de testes; são independentes da duração da janela de cota. A recuperação após revogação, falta de sessão ativa ou erro do provedor depende da origem.

## Contrato proposto para arquivo, CLI e MCP

Publicar uma projeção JSON versionada por escopo autorizado, a partir do núcleo Rust, separada do banco histórico. O exemplo usa dados sintéticos.

```json
{
  "v": 1,
  "domain_id": "personal",
  "environment_id": "pc-01",
  "generated_at": "2026-12-26T20:00:00Z",
  "routes": [{
    "id": "codex:local",
    "billing": "subscription",
    "limits": [{
      "limit_id": "lim-01",
      "cycle_id": "cycle-10",
      "window": "5h",
      "unit": "percent",
      "state": "fresh",
      "remaining": 65,
      "source": "codex_app_server",
      "observed_at": "2026-12-26T19:59:55Z",
      "expires_at": "2026-12-26T20:00:55Z",
      "reset_at": "2026-12-26T23:00:00Z"
    }]
  }]
}
```

- **Semântica.** `unit` distingue porcentagem, créditos e moeda. `generated_at` descreve o arquivo, enquanto `observed_at` descreve a medição. Se o provedor publicar seu próprio timestamp, preservar `source_updated_at` separadamente. Horário futuro anômalo, janela vencida ou schema incompatível impede usar o saldo. `cycle_id` usa um identificador oficial quando disponível ou um identificador local derivado do limite e do reset confirmado. Sem identificador nem reset confiável, retornar `cycle_id: null`. A leitura vigente pode ser exibida, e reservas nesse limite aguardam um ciclo verificável ou uma regra de reconciliação testada para aquele tipo de limite.
- **Arquivo.** Um escritor autorizado, local ao perfil, grava um temporário com ACL restrita no mesmo diretório e faz flush e substituição atômica compatível com Windows. Leitores recebem o documento velho completo ou o novo completo. Validam tamanho, versão, escopo, integridade estrutural e validade no momento de ler. Guardar recursos brutos, diretórios de projetos, IDs pessoais e chaves fora da projeção. ACL por usuário não isola processos do mesmo usuário; quando for preciso segregar agentes locais, exigir identidade verificável e um mediador autorizado ou recusar o compartilhamento.
- **CLI e MCP.** A CLI emite uma linha JSON UTF-8 e usa os códigos do plano. O servidor MCP local via stdio expõe primeiro `quota_status` e devolve o mesmo contrato filtrado. O fluxo padrão consulta a projeção sem iniciar provedor, rede, UI ou atualização implícita. stdout fica reservado ao dado ou ao protocolo; diagnósticos sanitizados vão para stderr. `allow` é seleção dentro da autorização existente. Configure a integração do T3 somente quando o binário e a identidade do cliente forem validados. [Transporte MCP](https://modelcontextprotocol.io/specification/latest/basic/transports)
- **Despacho e reservas.** A camada de orquestração confirma o mesmo domínio, conta, grupo, ciclo e todos os limites aplicáveis. Uma projeção estática informa o que foi observado. Reservas deverão usar uma autoridade transacional única, idempotência e margens por limite/ciclo. O mesmo grupo visto em dois computadores tem os mesmos IDs e saldo não somável. Uma janela incerta ou desatualizada, eventual cobrança sem autorização ou margem abaixo do piso local impede despacho. O arquivo não funciona como ticket.

| `state` da janela | Representação |
| --- | --- |
| `fresh` | Valor medido e vigente. `remaining` numérico, inclusive `0` quando esgotado. |
| `stale` | Último valor conhecido da mesma conta. `remaining` numérico para exibição e timestamp original, inclusive após reset sem nova amostra. |
| `unknown` | Janela esperada sem medida na resposta ou com unidade sem interpretação segura. `remaining: null`. |
| `unavailable` | A coleta falhou e inexiste amostra anterior utilizável para exibição. `remaining: null`. |
| `disabled`, `not_applicable`, `ambiguous` | Diferenciam desativação voluntária, janela que a fonte confirma não se aplicar e vínculo de conta incerto. `remaining: null` na projeção utilizável por agentes. |
| `unlimited` | A fonte confirma explicitamente que aquele limite é ilimitado. `remaining: null`. Os demais limites continuam sujeitos às suas regras. |

O resultado agregado usa `partial` quando parte das janelas esperadas tem leitura vigente ou ilimitada e outra parte está ausente, vencida ou inacessível. Cada janela mantém seu estado individual. Um retorno `partial` pode informar o usuário e bloqueia despacho se a janela pendente se aplica ao trabalho. O arquivo tem valor informativo dentro do perfil com ACL verificada; processos com a mesma identidade podem adulterá-lo. O orquestrador aceita autorizações e reservas somente da autoridade de escrita identificável numa fase posterior.

## Entregas e evidências

| Fase | Entrega | Aceite |
| --- | --- | --- |
| **0 · Estabilizar** | Fechar correções pendentes de Windows e testar a integração de `5b4ece4` e suas correções com a prévia macOS da `main` `8072949`. Endereçar localização oficial do Antigravity, separação Claude/API e falhas de cache. | Rust e interface no Windows; build e teste em host macOS antes de declarar paridade; confirmação local de painel oculto, reabertura e retomada. Nenhum teste usa conta ou compra real. |
| **1 · Projeção offline** | Biblioteca Rust, esquema v1 e fonte sintética. Publicação e leitura atômicas por escopo, primeiro em arquivo e CLI. | Zero rede e zero processos de provedor em leitura normal, inclusive com app fechado. Testar zero, ausente, parcial, ilimitado, reset passado, relógio futuro, dado vencido, arquivo truncado, permissão e leitura durante substituição. |
| **2 · Fontes reais com autorização** | Habilitação gradual de adaptadores comprovados; single-flight, backoff, histórico separado e diagnóstico sanitizado. | Fixtures de retomada, 429, timeout, cancelamento, duas contas, falha de uma janela, SQLite bloqueado e perda de processo. Candidatos novos estreiam com opt-in e dados simulados. |
| **3 · Agentes** | MCP stdio somente leitura usando a mesma biblioteca e projeção; validação em cliente T3 autorizado. | Paridade de arquivo, CLI e MCP para chave de janela, saldo e validade. Testar escopo negado, aliases ambíguos, protocolo limpo e ausência de chamadas externas. |
| **4 · Despacho** | Em fase separada, reservas locais com SQLite e coordenação entre computadores quando necessária. | Janelas concorrentes testadas numa única transação, retry idempotente, reconciliação sem dupla baixa e retirada da autoridade anterior antes da troca. Manter o medidor T3 atual em paralelo somente para comparação até validar a migração. |

A revisão deste estudo verifica fidelidade aos arquivos e às evidências (A1), rastreabilidade e condicionantes por fornecedor (A2), consistência do contrato e das falhas (A3) e etapas com testes executáveis sem conta real (A4). O aceite de implementação depende dos testes e da revisão independente de cada fase.

### Comandos e fixtures de validação

- **Disponíveis.** Na variante local Windows `5b4ece4`, executar da raiz `npm --prefix apps/desktop run test:ui`, `npm --prefix apps/desktop run test:ui:windows` e `powershell -NoProfile -ExecutionPolicy Bypass -File apps/desktop/scripts/test-windows.ps1`. Na `main` `8072949`, o workflow macOS já define testes, build universal e verificação de assinatura e DMG. Depois de integrar as variantes, executar esse workflow para o commit integrado e testar o runtime em Mac. [Workflow na revisão oficial](https://github.com/srbunnie/QuotaDesk/blob/8072949a3320dc41e01d1fdfd1abc73090712215/.github/workflows/macos.yml)
- **Alvo proposto para arquivo e CLI.** Criar o alvo `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test quota_projection_contract`. As fixtures `complete`, `missing_weekly`, `expired_reset`, `future_clock`, `unknown_cycle`, `two_machines_same_limit` e `broken_atomic_write` usam relógio e armazenador injetáveis. Assertar `remaining: null` em `unknown`, `0` em esgotamento válido, resultado `partial` quando faltar uma janela requerida, `stale` depois do reset, janela futura recusada e ciclo nulo inelegível para reserva. Simular o leitor durante troca de arquivo e validar apenas documentos completos.
- **Alvo proposto para T3 e MCP.** Testar `quota_status` via stdio e `quotadesk-cli quota --allow codex:fixture --json` contra a mesma fixture. Assertar igualdade de estado, saldo, origem, instantes e escopo após decodificar ambos. Injetar um adaptador que contabiliza qualquer tentativa de rede ou de iniciar processo e exigir ambos os contadores em zero em consultas offline, inclusive com app fechado e cache velho. Para a integração em cliente T3, verificar credenciais ausentes na entrada e saída e negar aliases fora do escopo.
