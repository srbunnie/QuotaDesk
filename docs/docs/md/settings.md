# Configurações

O que cada opção das sete abas faz: **Contas**, **Cartões**, **Aparência**, **Janela**, **Tela USB**, **Avisos** e **Sobre**.

Abra pelo ícone de engrenagem no topo do painel ou pelo menu da bandeja.

![Janela de configurações na aba Contas, com o estado e a ação principal de cada conta (dados simulados)](https://srbunnie.github.io/QuotaDesk/assets/screens/settings.png)

## Contas

Cada linha mostra a conta, o estado da leitura e uma ação principal:

| Ação | Quando aparece |
|---|---|
| **Verificar agora** | A conta está ligada. Lê de novo e atualiza o cartão. |
| **Conectar** ou **Reconectar** | O OpenRouter precisa do seu login no navegador. |
| **Ativar** | A conta está desativada. |
| **Atualizar instalação** | O Claude Code falta ou está antigo. Abre as instruções oficiais. |
| **Remover** | A integração está pausada. |

O botão **Mais opções** de cada linha traz o resto: **Editar conta**, **Atualizar instalação**, **Trocar conta** (OpenRouter), **Desativar conta** e **Remover conta**. A assinatura do Claude tem também **Usar cota do T3 Code** e **Configurar linha de status**. Veja [Conectar o Claude Code](connect-claude.md#outras-fontes).

Use **+ Adicionar conta** para acompanhar outra ferramenta. A assinatura do Claude e a Anthropic API são contas separadas e podem ficar ligadas ao mesmo tempo.

### Leituras

| Opção | O que faz |
|---|---|
| **Intervalo de consulta** | De quanto em quanto tempo o painel pede os números: 15, 30 ou 60 segundos. Cada ferramenta tem o próprio ritmo, então nem todo pedido traz uma leitura nova. |
| **Última consulta** | Quando o painel pediu os números pela última vez. |
| **Última leitura válida** | Quando chegou o número válido mais recente. |

Para ler tudo na hora, use o botão de atualizar no topo do painel (`F5`).

### Cotas para agentes

**Permitir consulta** deixa o Claude Code, o Codex e o T3 Code verem quanto resta em cada conta e pedirem uma leitura nova. Começa desligado e existe só no Windows. O passo a passo está em [Cotas para agentes](agent-quotas.md).

### Configuração inicial

**Refazer a configuração inicial** abre de novo o assistente de primeiro uso.

## Cartões

- **Lista de ferramentas:** ligue ou desligue cada cartão e escolha a ordem, arrastando ou com as setas do teclado no controle de ordem.
- **Mostrar limite de 5 horas** e **Mostrar limite semanal:** valem para os cartões, a barra lateral e a tela USB.
- **Créditos e custo de API:** mostra os dois, só os créditos (OpenRouter) ou só o custo (Anthropic API).

Para esconder uma janela em um cartão só, use o menu `⋯` dele.

## Aparência

| Opção | O que faz |
|---|---|
| **Visual do painel** | **Escritório** (voxel animado), **Retrô** (três mesas clássicas) ou **Só os cartões**. |
| **Plano de fundo** | **Céu da hora local** ou **Noite**. |
| **Animação dos personagens** | Liga ou desliga o movimento dos personagens. |
| **Animação das telas do escritório** | Liga ou desliga o movimento das telas das salas. |
| **Escala** | De 80% a 120%. |
| **Brilho das bordas** | **Sem brilho**, **Suave** ou **Normal**. |
| **Fonte do texto** | **Roboto**, **JetBrains Mono** ou **Fonte do sistema**. |
| **Fonte dos títulos e números** | **Exo 2**, **Roboto** ou **JetBrains Mono**. |

A previsão do tempo online está pausada. O céu do escritório segue a hora local.

## Janela

| Opção | O que faz |
|---|---|
| **Sempre no topo** | Mantém o painel acima das outras janelas. |
| **Fixar a posição** | Impede arrastar o painel sem querer. |
| **Iniciar com o Windows** | Abre o QuotaDesk quando você entra no Windows. Disponível na versão empacotada. |
| **Exibir menu superior** | Desligado, o menu aparece ao passar o mouse no topo. |
| **Tamanho do painel** | **Desktop** ou **Compacto**. `F11` também alterna. |
| **Barra lateral** | Liga a faixa de cotas na borda da tela. |
| **Monitor** e **Borda** | Onde a barra fica: qualquer monitor, à esquerda, à direita, em cima ou embaixo. |
| **Estilo da barra lateral** | **Minimalista** (anéis e balão) ou **Expandido** (lista com barras). |
| **Fixar a barra lateral** | Desligado, ela recolhe e abre ao passar o mouse. |

## Tela USB

| Opção | O que faz |
|---|---|
| **Tela USB Turing** | Liga a tela de 3,5" (Turing Smart Screen ou compatível). Veja [Mini monitor](use.md#mini-monitor-tela-turing-35-e-simulador). |
| **Estado da tela USB** | Mostra *Conectada em COMx*, *Encontrada em COMx · desligada* ou *Nenhuma tela USB encontrada*. |
| **Tela USB deitada** | Gira a imagem 90° para a tela apoiada na horizontal. |
| **Procurar a tela de novo** | Procura outra vez nas portas. Feche antes o programa do fabricante. |
| **Simular tela no computador** | **Abrir prévia** mostra a tela em uma janela, com zoom e troca de página. |
| **Ferramentas por tela** | 1, 2 ou 3. Menos ferramentas deixam os números maiores. |
| **Mostrar personagens na tela USB** | Desligado, a tela toda fica para barras e números. |
| **Tamanho das informações** | **Padrão**, **Grande** ou **Extra grande**, para ler de longe. |
| **Mostrar cabeçalho na tela USB** | Logo e hora no topo. |
| **Troca de página na tela USB** | A cada 5, 8, 12 ou 20 segundos, ou fixo na 1ª página. |
| **Ferramentas exibidas na tela USB** | Escolha só as que quer acompanhar ali. |

## Avisos

| Opção | O que faz |
|---|---|
| **Som ao pedir atenção** | Toca um alerta discreto quando uma IA pede sua resposta ou permissão. |
| **Avisar pendências** | Mostra uma notificação do Windows quando o Claude Code espera por você. |
| **Avisar renovação de cota** | Avisa quando uma leitura válida mostra que a cota renovou. |

## Sobre

| Opção | O que faz |
|---|---|
| **Versão** | Mostra a versão, a plataforma e a data da compilação. |
| **Verificar atualização** | Consulta a última versão no GitHub, só quando você clica. Se houver uma mais nova, aparece **Abrir página da versão**. |
| **Copiar diagnóstico** | Copia um resumo técnico sem dados pessoais nem credenciais. Nada é enviado. |

## Onde as preferências ficam

Preferências, contas e estado da janela ficam em **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` e `window-state.json`). Atualizar ou reinstalar o QuotaDesk preserva seus dados locais. Nunca anexe esses arquivos em issues ou PRs.
