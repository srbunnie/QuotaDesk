# Configurações

O que cada opção das cinco abas de configurações faz: Geral, Aparência, Avisos, Dados e Ferramentas.

Abra pelo botão de configurações no topo do painel.

![Janela de configurações na aba Geral, com Idioma, Iniciar com o Windows e Sempre no topo](https://srbunnie.github.io/QuotaDesk/assets/screens/settings.png)

## Geral

| Opção | O que faz |
|---|---|
| **Idioma / Language** | **Automático** (segue o Windows), **Português** ou **English**. O QuotaDesk reinicia para aplicar. Também fica no menu da bandeja. |
| **Sempre no topo** | Mantém o painel acima das outras janelas. |
| **Fixar a posição** | Impede de arrastar o painel. |
| **Iniciar com o Windows** | Abre o QuotaDesk quando você entra no Windows. |
| **Exibir menu superior** | Mostra a barra de botões no topo do painel. Ligado por padrão. |
| **Minimizar para a bandeja** | Esconde o painel; ele continua no ícone da bandeja. |
| **Desligar o QuotaDesk** | Fecha o app. |
| **Resolução** | Desktop ou mini monitor 480×320. `F11` alterna. |
| **Segunda tela (mini monitor)** | Liga a tela USB de 3,5" ou o monitor pequeno ao lado. Veja [Mini monitor](use.md#mini-monitor). |
| **Estado da tela USB** | Mostra *conectada em COM3*, *encontrada* ou *nenhuma tela encontrada*, e o ritmo real: envios por segundo e KB/s. |
| **Procurar a tela de novo** | Refaz a busca. Feche antes o programa do fabricante da tela: só um programa por vez usa a porta. |
| **Tela USB deitada** | Para a tela apoiada na horizontal: o QuotaDesk desenha o layout 480×320 e gira a imagem 90°. Desligado por padrão. |

## Aparência

| Opção | O que faz |
|---|---|
| **Visual do painel** | **Escritório** (animado), **Retrô** ou **Só os cards**. |
| **Barra na borda da tela** | **Anéis**, **Minimalista** ou **Desligada**. É o resumo sempre à vista, colado na borda do monitor. |
| **Fixar a barra (mantê-la aberta)** | Desligado, a barra recolhe e abre ao passar o mouse. Também dá para ligar com o botão direito na barra. |
| **Escala** | 70%, 80% (padrão), 100% ou 120%. |
| **Brilho das bordas** | Sem brilho, suave ou normal. |
| **Fonte do texto** | JetBrains Mono (padrão), Roboto, Exo 2 ou a clássica (Cascadia). Muda na hora. |
| **Fonte dos títulos e números** | Exo 2 (padrão), Geist Pixel, Jersey 25 ou a clássica, a fonte pixelada original dos cards. Muda na hora. |

## Avisos

| Opção | O que faz |
|---|---|
| **Som ao pedir atenção** | Toca um som quando um agente precisa de você. |
| **Avisar pendências** | Notifica perguntas e permissões aguardando você. Clique na notificação *Aguardando você* para ver a lista. |
| **Falas reais dos agentes** | O balão do personagem mostra o título da tarefa e a última ação ("Executou o comando"). Montado só com nomes de eventos e ferramentas, nunca com o conteúdo dos prompts. |
| **Avisar renovação de cota** | Notifica quando uma cota renova. |

## Dados

| Opção | O que faz |
|---|---|
| **Atualização automática** | Manual, ou a cada 1, 5, 15 ou 30 min. |
| **Atualizar agora** | Lê todas as ferramentas de novo. Atalho: `F5`. |
| **Última atualização** | Horário da última leitura. |

## Ferramentas

Uma caixa por ferramenta. Desmarque as que você não usa para escondê-las.

No fim da aba, **Adicionar provedor › Ver guia** abre a página [Adicionar provedor](add-provider.md).

## Onde as preferências ficam

Em `%LOCALAPPDATA%\AIUsageMonitor\settings.json` (ou na pasta do ambiente, veja [Ambientes](develop.md#ambientes)). Atualizar ou reinstalar o QuotaDesk não mexe nesse arquivo. Nunca anexe ele em issues.

> **Abrir o Claude Code ao iniciar** não existe mais. Para atualizar a cota exata do Claude, use o menu do card do Claude › **Abrir Claude Code no terminal**.
>
> **Versão 0.5.0 (Tauri 2):** as configurações ficam em seis abas (Geral, Conexões, Monitores, Aparência, Avisos e Dados), incluindo **Simulador Turing**, customização de leitura à distância da tela de 3,5" e botão `+ Adicionar` provedor/conexão. Veja [Nova geração desktop](desktop.md#configuracoes).
