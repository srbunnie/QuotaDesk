# Visão geral

O QuotaDesk é um app de bandeja para Windows que mostra quanto ainda dá para usar de cada IA, sem abrir nenhuma delas.

![Painel do QuotaDesk com Codex, Claude Code e Antigravity trabalhando (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/panel-working.png)

Um escritório animado fica no canto da tela. Cada IA tem uma sala e um personagem que digita quando ela trabalha, pensa quando espera por você, toma café ou cochila quando está parada e procura sinal no celular quando não há leitura. Os cards mostram a cota de 5 horas e a semanal, o ritmo de gasto, quando a cota acaba nesse ritmo e quando renova.

## O que ele acompanha

| Ferramenta | Dados | De onde vem |
|---|---|---|
| **Codex** | cotas de 5 horas e semanal, resets disponíveis e estado | `codex app-server` e logs locais de sessão |
| **Claude Code** | cotas de 5 horas e semanal, estado em tempo real, pendências e custo API opcional | comando oficial `/usage` do Claude Code, com fontes locais de apoio, hooks locais e Anthropic API |
| **Antigravity** | cotas por grupo de modelos | CLI oficial (`agy usage --json`, Windows) |
| **OpenRouter** | saldo de créditos da conta | MCP oficial (`get-credits`) com OAuth no navegador |
| **Figma** | disponibilidade global do serviço | página pública de status |

Magnific, Cursor, Kimi Code e OpenCode Go estão pausados.

Leituras antigas aparecem como desatualizadas e uma fonte que muda de formato vira "sem sinal": o QuotaDesk nunca inventa um número, e registra quando cada leitura foi verificada, tentada e atualizada na fonte. `~` marca previsões de ritmo.

## Para que serve

- **Não estourar a cota no meio de uma tarefa.** A barra de cada card tem uma marca de ritmo. Se você gasta mais rápido do que a janela permite, o card avisa quando a cota acaba nesse ritmo, antes de renovar.
- **Saber quando um agente está esperando por você.** Quando uma sessão do Claude Code pede permissão ou faz uma pergunta, o personagem fica pensando, o card ganha um selo e o Windows mostra uma notificação.
- **Escolher a ferramenta certa para a próxima tarefa.** Todas as cotas ficam lado a lado.
- **Deixar seus agentes verem as cotas.** Claude Code, Codex e T3 Code podem consultar quanto resta antes de dividir o trabalho. Veja [Cotas para agentes](agent-quotas.md).
- **Acompanhar créditos pré-pagos** da OpenRouter: saldo, gasto por dia e previsão de quando acaba.
- **Ver de relance, sem abrir nada**, pela barra na borda da tela e pelo ícone da bandeja.

## Comece por aqui

1. [Instale o QuotaDesk](install.md): um comando no PowerShell, sem administrador.
2. Conecte as ferramentas que você usa: [Codex](connect-codex.md), [Claude Code](connect-claude.md), [Antigravity](connect-antigravity.md), [OpenRouter](connect-openrouter.md) e [Figma](connect-figma.md).
3. Aprenda a [usar o painel](use.md) e ajuste as [configurações](settings.md).

| Ferramenta | O que você faz | Tempo |
|---|---|---|
| [Codex](connect-codex.md) | Ter o Codex instalado e logado | — |
| [Claude Code](connect-claude.md) | Ter o Claude Code instalado e logado | — |
| [Antigravity](connect-antigravity.md) | Usar a CLI oficial no Windows | — |
| [OpenRouter](connect-openrouter.md) | Clicar em **Conectar** e fazer login no navegador | 1 min |
| [Figma](connect-figma.md) | Nada | — |

## Onde ficam as ações citadas nesta documentação

- **Menu da bandeja:** clique com o botão direito no ícone do QuotaDesk perto do relógio. Ele abre o painel, as configurações ou encerra o app.
- **Contas:** a primeira aba das configurações. É onde você conecta, confere e remove cada ferramenta.
- **Menu do card:** o botão de menu no canto de cada card do painel.
- **Configurações:** o botão de configurações no topo do painel.

## Privacidade em uma frase

Tudo roda na sua máquina: o QuotaDesk não envia prompts, não chama modelos e não lê credenciais do Claude nem do Codex. Os detalhes estão em [Privacidade e segurança](privacy.md).

> Todas as imagens desta documentação usam **dados simulados**.
