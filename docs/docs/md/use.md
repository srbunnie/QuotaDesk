# Usar o painel

Como ler os cards, o escritório, a barra na borda da tela, o mini monitor e os avisos, e o que cada clique faz.

![Painel com a cota de 5 horas do Codex esgotada, Claude a 93% e 2 pendências aguardando (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/panel-waiting.png)

## O escritório

Cada IA tem uma sala e um personagem que traduz o estado sem você precisar ler números:

| O personagem… | Quer dizer |
|---|---|
| digita | a IA está trabalhando |
| pensa | a IA está esperando por você (permissão ou pergunta) |
| toma café | a IA está ociosa |
| procura sinal no celular | não há leitura da ferramenta |

Nos modos **Escritório** (padrão), **Retrô** e **Só os cartões** (trocados em **Configurações › Aparência**), você adapta o painel ao espaço da sua mesa:

![Visual Retrô clássico de três mesas e cards numéricos grandes (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/panel-retro.png)

As janelas do escritório acompanham o relógio local. A previsão online está pausada.

## Os cards

Cada card mostra as janelas configuradas (como **5 HORAS** e **SEMANAL**, saldo de créditos da OpenRouter ou custo 30d na Anthropic API), o ritmo de gasto e a previsão de renovação.

- **Marca de ritmo:** a linha vertical na barra mostra onde o gasto estaria se você consumisse a cota de forma uniforme até renovar.
- **`↻ N` (créditos de reset):** quando a ferramenta informa créditos extras de reset disponíveis (como no Codex), o badge verde ao lado do status mostra quantos restam e quando vencem.
- **`~`:** marca previsões, como *Esgota em ~2 h*. É uma conta feita com o seu ritmo, não um dado da ferramenta.
- **Leitura desatualizada:** quando uma fonte não responde, o card preserva a última leitura e indica o estado; o QuotaDesk nunca inventa números.
- **Sino de pendências:** no topo do painel, um contador no ícone de sino mostra quantas sessões do Claude Code aguardam sua resposta ou permissão.

### O menu do card

O botão **`⋯`** no canto de cada card reúne as ações daquela ferramenta:

- **Atualizar consumo:** consulta a ferramenta agora.
- **Histórico de uso…:** gráfico e tabela com as leituras dos últimos 90 dias.
- **Trocar conta…** (OpenRouter) ou **Como conectar…**, que abre a página da ferramenta nesta documentação.
- **Ver pendências:** abre a lista de sessões aguardando você.
- **Próximo grupo / modelo** (no Antigravity).
- **Nível visual:** só ícone, ícone + estado ou dados completos.
- **Janelas visíveis:** marque quais janelas exibir neste card sem alterar os alertas em segundo plano.
- **Ocultar esta ferramenta:** remove o cartão do painel. Para trazer de volta, use **Configurações › Cartões**.

## Avisos

- **Aguardando você:** quando uma sessão do Claude Code pede permissão ou faz uma pergunta, o Windows exibe a notificação do sistema e o sino no topo ganha o contador.
- **Renovação:** notifica quando uma janela de cota renova (**Configurações › Avisos › Avisar renovação de cota**).
- **Som:** toca um sinal discreto quando uma ferramenta pede atenção (**Som ao pedir atenção**).

## A barra lateral na borda da tela

![Barra lateral minimalista com anéis duplos e balão de previsão do Claude Code (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/notch.png)

A barra lateral encaixa em qualquer borda de qualquer monitor em dois estilos (**Configurações › Janela › Estilo da barra lateral**):

- **Minimalista (estilo notch):** recolhida, vira uma faixa fina na borda do monitor; ao passar o mouse, abre instantaneamente (sem atraso de animação) os anéis duplos por IA — 5 horas no anel externo e semanal no interno — e o balão com uso, ritmo, renovação e previsão de esgotamento. Clique no balão para alternar entre *Renova em* e *Esgota em*.
- **Expandido:** lista compacta com barras horizontais/verticais.
- **Botão direito na barra:** permite manter a barra aberta (fixa), abrir o painel completo, trocar de estilo, reposicionar/centralizar na borda ou desligar. Arraste para movê-la entre bordas.

## O ícone da bandeja

O ícone perto do relógio traz medidores coloridos para suas ferramentas. O clique direito abre um menu com **Abrir QuotaDesk**, **Configurações** e **Sair**.

## Mini monitor (tela Turing 3,5") e Simulador

![Simulador Turing 3,5 polegadas exibindo o quadro 480x320 com zoom e paginação (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/turing-sim.png)

Conecte uma tela USB-C de 3,5" (Turing Smart Screen e clones compatíveis via CH340) para ter um painel permanente ao lado do teclado:

1. Feche o programa do fabricante da tela USB (apenas um aplicativo por vez pode abrir a porta serial).
2. Abra **Configurações › Tela USB** e ligue **Tela USB Turing**. Se ela fica na horizontal, ligue também **Tela USB deitada** (layout 480×320 girado 90°).
3. Ajuste **Ferramentas por tela** (`1`, `2` ou `3`), oculte personagens ou cabeçalho, amplie o tamanho das informações e escolha quais ferramentas aparecem.
4. Use **Simular tela no computador › Abrir prévia** para testar e ajustar o layout ao vivo em `1×`, `1,5×` ou `2×` antes mesmo de enviar para o hardware.

## Atalhos

| Tecla | O que faz |
|---|---|
| `F5` | Atualiza todas as ferramentas imediatamente (com anel de progresso no botão de atualizar) |
| `F11` | Alterna a resolução entre **Desktop** e **Compacto** |
| `Esc` | Fecha menus e janelas modais abertas |
