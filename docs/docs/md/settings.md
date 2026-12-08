# Configurações

O que cada opção das seis abas de configurações do QuotaDesk faz: **Geral**, **Conexões**, **Monitores**, **Aparência**, **Avisos** e **Sobre**.

Abra pelo ícone de engrenagem no topo do painel.

![Janela de configurações v0.5.0 com as seis abas: Geral, Conexões, Monitores, Aparência, Avisos e Sobre](https://srbunnie.github.io/QuotaDesk/assets/screens/settings.png)

## Geral

| Opção | O que faz |
|---|---|
| **Sempre no topo** | Mantém o painel acima das outras janelas. |
| **Fixar a posição** | Impede de arrastar o painel. |
| **Iniciar com o sistema** | Abre o QuotaDesk quando você entra no Windows (disponível na versão instalada). |
| **Exibir menu superior** | Ligado, deixa a barra de ações fixa no topo; desligado, o menu recolhe em uma faixa discreta e abre ao passar o mouse. |
| **Minimizar para a bandeja** | Esconde o painel; ele continua rodando no ícone da bandeja. |
| **Atualização automática** | **15 segundos**, **30 segundos** ou **60 segundos**. |
| **Atualizar agora** | Lê todas as ferramentas imediatamente (atalho `F5`) e mostra o horário da última consulta. |

## Conexões

- **Lista de ferramentas:** ligue ou desligue cada IA e **arraste pela alça** para escolher a ordem dos cards e salas.
- **Consumo e atualização em cada conexão:** **Verificar consumo** relê a fonte e mostra os valores que ela devolveu, indicando quando a amostra está desatualizada; **Atualizar leitura** (assinaturas) pede uma leitura nova à fonte; **Atualizar instalação** abre as instruções oficiais para atualizar o Codex, o Claude Code, o Antigravity ou o OpenCode. Para o Claude, também há **Configurar linha de status** e **Usar cota do T3 Code** (veja [Conectar o Claude Code](connect-claude.md)).
- **Adicionar provedor / conexão:** clique em **`+ Adicionar`** para conectar uma conta (OAuth ou chave de API protegida por DPAPI) ou em **Gerenciar** para verificar, editar, habilitar/desabilitar ou remover conexões avançadas. Veja também [Adicionar provedor](add-provider.md).
- **Clima:**
  - **Clima real na janela:** ligado, exibe nuvens, chuva, tempestade, neve, neblina e fases do dia reais nas janelas do escritório; desligado, segue apenas o relógio local.
  - **Local e temperatura (°C / °F):** busque uma cidade pelo nome ou informe coordenadas (`-23.55, -46.63`). Dados gratuitos via **Open-Meteo** com reserva **MET Norway** (CC BY 4.0), sem telemetria.

## Monitores

| Opção | O que faz |
|---|---|
| **Resolução** | **Desktop** ou **Compacto**. `F11` também alterna. |
| **Segunda tela (mini monitor)** | Liga a tela USB de 3,5" (Turing Smart Screen ou compatível). Veja [Mini monitor](use.md#mini-monitor). |
| **Estado da tela USB** | Mostra *Conectada em COMx*, *Encontrada em COMx · desligada* ou *Nenhuma tela USB encontrada*. |
| **Tela USB deitada** | Desenha o layout horizontal 480×320 e gira 90° ao enviar para a tela física. |
| **Procurar a tela de novo** | Revarre as portas seriais. Feche antes o software do fabricante da tela. |
| **Simular tela no computador** | **Abrir prévia** inicia o **Simulador Turing 3,5"** na área de trabalho com zoom (1×, 1,5×, 2×) e troca de página. |
| **Providers por tela** | **1 por tela (distância)**, **2 por tela** ou **3 por tela (padrão)**. |
| **Mostrar personagens no Turing** | Ocultar libera o frame para barras e percentuais ainda maiores. |
| **Tamanho das informações** | **Padrão**, **Grande** ou **Extra grande** para leitura à distância. |
| **Mostrar cabeçalho no Turing** | Mostra logo, relógio, clima e LED geral de estado no topo da telinha. |
| **Troca de página no Turing** | Alterna automaticamente a cada 5, 8, 12 ou 20 segundos, ou mantém fixo na 1ª página. |
| **Provedores exibidos no Turing** | Escolha livremente quais ferramentas aparecem na segunda tela. |
| **Barra lateral** | Liga a barra presa na borda do monitor escolhido (**Esquerda**, **Direita**, **Em cima** ou **Embaixo**). |

## Aparência

| Opção | O que faz |
|---|---|
| **Visual do painel** | **Escritório** (voxel animado), **Retrô** (escritório clássico de três mesas e cards retrô) ou **Só os cartões**. |
| **Plano de fundo** | **Céu da hora local** ou **Noite** permanente. |
| **Animação das personas / monitores** | Liga ou desliga separadamente o movimento dos personagens e das telas das salas. |
| **Cotas e custos** | Alterna exibição global das janelas de **5 horas**, **semanal** e **Créditos + Custo API** (OpenRouter, Magnific e Anthropic API). |
| **Estilo da barra lateral** | **Minimalista** (aba estilo notch instantânea on/off com anéis duplos e balão) ou **Expandido**. |
| **Fixar a barra lateral** | Desligado, recolhe em uma faixa fina e abre instantaneamente ao passar o mouse. |
| **Escala** | 80%, 90%, **100% (padrão)**, 110% ou 120%. |
| **Brilho das bordas** | **Sem brilho**, **Suave** ou **Normal**. |
| **Fonte do texto / títulos e números** | **Roboto** ou **JetBrains Mono** no texto; **Exo 2**, **Roboto** ou **JetBrains Mono** nos títulos e percentuais. |

## Avisos

| Opção | O que faz |
|---|---|
| **Som ao pedir atenção** | Toca um alerta discreto quando uma IA pede sua resposta ou permissão. |
| **Avisar pendências** | Dispara notificação do Windows quando o Claude Code aguarda permissão ou pergunta. |
| **Avisar renovação de cota** | Notifica quando uma janela esgotada volta a ficar disponível. |

## Sobre

| Opção | O que faz |
|---|---|
| **Versão instalada** | Mostra a versão, a plataforma e a data e hora (UTC) da compilação, por exemplo *Versão 0.5.1 · Windows x64 · compilada em 03/12/2026, 18:37:00 UTC*. |
| **Verificar atualização do QuotaDesk** | Consulta a última release pública no GitHub (só quando você clica) e oferece o link para baixar se houver uma versão mais nova. |

## Onde as preferências ficam

Preferências, conexões protegidas por DPAPI e estado da janela ficam em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` e `window-state.json`). Atualizar ou reinstalar o QuotaDesk preserva seus dados locais. Nunca anexe esses arquivos em issues ou PRs.
