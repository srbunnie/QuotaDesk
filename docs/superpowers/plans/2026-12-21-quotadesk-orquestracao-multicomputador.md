# QuotaDesk e T3 Code em vários computadores

Complementa o [plano de CLI e MCP local](2026-12-20-quotadesk-cli-mcp.md). O QuotaDesk mede cotas e registra reservas. O T3 Code verifica acesso ao projeto e ao modelo antes de despachar. A autorização para ler uma cota é independente da autorização para usar a conta que a consome.

## Inventário por domínio

Cada domínio autorizado, por exemplo pessoal ou trabalho, mantém seu inventário e seu livro de reservas. Use apelidos e IDs opacos. Registre separadamente quem mede, onde o agente pode executar e de qual limite o trabalho debita.

| Registro | Campos mínimos |
| --- | --- |
| Ambiente | ID e apelido, domínio, estado da conexão e rotas autorizadas. O T3 confirma repositório, revisão, permissões e ferramentas antes de usar a máquina. |
| Rota | Ambiente executor, provider, apelido da conta ou organização, plano, modelo confirmado, tipo de cobrança e IDs dos limites aplicáveis. |
| Limite lógico | ID estável, provider, escopo de cobrança confirmado, unidade e tipo de janela. Saldo, origem, horário da leitura, validade e ciclo identificam cada amostra. |
| Reserva | ID da solicitação, ticket, domínio, rota, ambiente executor, valor por limite e ciclo, situação e evidência da contabilização. |

Instalações da mesma conta apontam para os mesmos limites compartilhados. Contas que debitam de um orçamento comum também compartilham o ID desse orçamento. Contas independentes têm IDs distintos após confirmação. Cada rota pode debitar de vários limites, incluindo um orçamento comum e uma janela específica do modelo. Nome do plano, nome da máquina e apelido da conta não comprovam independência. Uma conta nova, uma troca de workspace ou uma associação incerta exige reconciliação antes de habilitar o despacho.

## Decisão de despacho

1. O T3 filtra por domínio, projeto, permissões, máquina alcançável e acesso confirmado ao provider e ao modelo. Crédito pago exige autorização financeira separada.
2. A CLI atualiza os limites pertinentes, identifica a janela em que cada leitura vale e desconta reservas ainda invisíveis na medição. Uma janela que o provedor confirma inexistir é diferente de uma janela esperada sem leitura.
3. A autoridade de reservas simula o custo conservador da etapa em cada limite. Sob o piso de 20% de saldo atual ou projetado, falha com motivo específico. Atingir 20% de saldo atual suspende novos débitos. Entre 20% e menos de 40% projetados, a rota elegível usa esforço econômico. O menor percentual restante determina a margem. Créditos e pontos percentuais mantêm unidades distintas.
4. Uma única transação verifica e reserva todos os limites aplicáveis. O T3 inicia a execução após receber o ticket, revalidar o destino e confirmar a identidade do modelo. A mesma solicitação retorna o ticket original em caso de retry. A reutilização do ID com parâmetros diferentes retorna erro.
5. No cancelamento antes do consumo, libera o ticket. No término, libera a parcela comprovadamente não usada e mantém o consumo reservado até conciliá-lo com a leitura. Após perda de conexão ou resultado ambíguo, mantém a reserva e confere o estado da execução antes de tentar novamente. Ausência de heartbeat, passagem do tempo e uma renovação prevista não provam que o débito foi contabilizado.

| Situação | Decisão |
| --- | --- |
| A mesma assinatura mostra 51% nos dois PCs | Uma leitura atual por limite. Com 4 pontos comprometidos e 5 estimados, restam 42% projetados na janela em questão. |
| Uma conta tem 35% semanal e outra independente tem 70% | Duas rotas, cada uma com seu próprio saldo, janelas e compromissos. O T3 avalia qual delas é elegível para o projeto. |
| Uma conta tem 70% em 5 horas e 23% semanal, com mais 4 pontos previstos em ambas | A janela semanal chega a 19%. A etapa fica bloqueada para essa rota até nova leitura ou redução comprovada do custo. |
| O executor fica offline depois de aceitar uma tarefa | Mantém o ticket e verifica o resultado antes de reenviar. Uma leitura armazenada pode ser exibida com seu horário, sujeita à validade da fonte. |

## Adoção

1. **Agora, com o medidor local.** Inventariar por domínio e confirmar quais janelas são compartilhadas. Designar uma máquina responsável por despachos em cada cota compartilhada e serializar a execução nessa cota. A troca de responsável exige suspender novos despachos, conferir tarefas em curso e conciliar os tickets. Enquanto não houver coordenação confiável ou se houver consumo externo relevante que impeça a projeção, suspender novos despachos nessa cota. Cotas comprovadamente independentes podem continuar locais.
2. **CLI e MCP stdio.** Entregar a CLI e o MCP local previstos no plano principal. Comparar leituras e projeções com o medidor existente. Conciliar o livro anterior antes de trocar a autoridade de escrita. Apps e MCP usam a mesma lógica de reservas da CLI.
3. **Coordenação entre máquinas.** Introduzir um coordenador autenticado por domínio só após validar o fluxo local. Cada executor continua com as credenciais do provedor na origem. Enviar apenas IDs opacos e dados de janelas e reservas autorizados, sem credenciais de provedores, prompts, caminhos locais, logs de sessão ou conteúdo dos projetos. Cada máquina só acessa rotas do próprio domínio. Indisponibilidade da autoridade bloqueia novas reservas compartilhadas. A vinculação das máquinas pelo T3 permite consultar alcance e operar em um ambiente elegível. A vinculação, por si só, não coordena as reservas.

## Evidências para adoção

- A mesma conta em dois PCs e duas contas sob um orçamento comum comprometem os mesmos limites uma única vez, inclusive com dois despachos concorrentes.
- Contas comprovadamente independentes preservam limites distintos. Uma conta sem vínculo confirmado, uma janela esperada sem dados e uma máquina de outro domínio são recusadas.
- Duas reservas concorrentes para vários limites não furam o piso e não deixam reservas parciais. Retentativa idêntica retorna o mesmo ticket.
- Medição atrasada, ciclo novo ainda não confirmado, consumo externo, interrupção e cancelamento mantêm o saldo reconciliável. Nenhum ticket pode ser liberado por outro domínio.
- CLI e MCP retornam decisões equivalentes para a mesma entrada. O conector do provider não é usado para copiar credenciais ou mudar automaticamente de conta. Qualquer despacho pago exige autorização separada.

Este documento descreve a operação desejada. A coordenação entre máquinas depende de implementação e teste com os executores autorizados.
