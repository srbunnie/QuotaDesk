# Versão nova (Tauri)

A versão nova do QuotaDesk é reescrita em Tauri e está em validação no Windows. Ela mantém o escritório, os cards e a privacidade da versão atual, e simplifica as configurações.

> **Em validação:** a versão publicada para instalar continua sendo a atual (WinForms). A versão Tauri ainda não tem instalador público; esta página descreve o que ela traz.

## O que muda

- **Configurações simples:** uma engrenagem no topo abre seis abas, com uma opção por linha.
- **Mais ferramentas:** além das seis atuais, lê Cursor, Kimi Code e OpenCode Go.
- **Clima de qualquer lugar do planeta:** busca pela cidade ou por coordenadas, grátis e sem conta.
- **Barra na borda no estilo de uma notch:** anéis por ferramenta, balão com a previsão, botão direito e arrastar para qualquer borda.
- **Visual Retrô:** o escritório clássico de três mesas, com os cards originais.
- **Animações de clima:** nuvens, garoa, chuva, tempestade com relâmpago, neve e neblina nas janelas.
- **Cota exata do Claude** pela linha de status do Claude Code, com o histórico do app Claude como reserva.

## Cabeçalho

Os botões ficam sempre à vista: avisos pendentes, som, fixar a posição, sempre no topo, atualizar (`F5`), compactar (`F11`), minimizar para a bandeja, configurações e sair. Com **Exibir menu superior** desligado, o cabeçalho some e aparece ao passar o mouse no topo.

## Configurações

| Aba | O que tem |
|---|---|
| **Geral** | sempre no topo, fixar a posição, iniciar com o sistema, exibir menu superior, minimizar para a bandeja |
| **Conexões** | ligar e ordenar as ferramentas, **Conectar** quando falta conexão, clima e **Conexões avançadas** (verificar, reinstalar, editar, remover, chave de API, outra conta) |
| **Monitores** | resolução (Desktop ou Compacto), segunda tela USB, tela deitada, barra lateral (monitor e borda) |
| **Aparência** | visual do painel (Escritório, Retrô ou Só os cartões), plano de fundo, animações, estilo da barra, escala de 80% a 120%, brilho das bordas e fontes |
| **Avisos** | som ao pedir atenção, pendências do Claude Code, renovação de cota |
| **Dados** | atualização automática, atualizar agora e última atualização |

## Cards

O botão **⋯** de cada card abre o menu da ferramenta:

- atualizar o consumo;
- conectar ou trocar conta;
- como conectar;
- pendências;
- próximo grupo ou ferramenta;
- **Nível visual**: só ícone, ícone e estado, ou dados completos;
- **Janelas visíveis**: 5 horas e semanal;
- ocultar a ferramenta.

As barras mostram um marcador de ritmo: onde o uso estaria se a cota fosse gasta por igual até a renovação.

No visual **Retrô**, cada card mostra uma janela grande (as bolinhas alternam entre 5 horas e semanal), a outra numa barra fina e a caixa **RENOVA EM** com dia e hora.

## Clima

Em **Configurações › Conexões › Clima**, busque a cidade pelo nome e escolha na lista, que mostra estado e país para separar homônimos. Ou digite coordenadas, como `-23.55, -46.63`; elas são salvas sem passar pela busca. Escolher o local liga o clima, e a temperatura pode ser em °C ou °F.

Os dados vêm do Open-Meteo e, se ele estiver fora do ar, do MET Norway, ambos grátis, sem conta e com licença CC BY 4.0. Só saem do computador o nome digitado na busca e, a cada 30 minutos, a posição arredondada para cerca de 1 km.

## Barra na borda

A barra lateral fica em qualquer borda de qualquer monitor e tem dois estilos:

- **Minimalista:** uma aba preta presa à borda, inspirada no Codenotch. Recolhida, é uma faixa fina com duas barrinhas por ferramenta. Ao passar o mouse, abre com um anel por ferramenta (5 horas por fora, semanal por dentro). Sobre uma ferramenta, um balão mostra a renovação, o uso, a folga ou o ritmo e a previsão.
- **Expandido:** a lista com barras.

Clique com o botão direito para manter a barra aberta, abrir o painel, trocar de estilo, centralizar na borda ou desligar. Para mudar a barra de lugar, arraste: ela encaixa na borda mais próxima e guarda a posição.

## Claude por assinatura

A versão nova lê a cota do Claude de duas fontes locais:

1. **Linha de status do Claude Code (exata):** depois de cada resposta no terminal, o Claude Code entrega os limites da conta a um script do QuotaDesk, que grava só o percentual e a renovação de 5 horas e da semana. Veja como ativar em [Conectar o Claude Code](connect-claude.md#versao-nova-tauri).
2. **Histórico do app Claude:** amostras a cada ~15 minutos, só com o app aberto e sem horário de renovação.

Vale a leitura mais recente. O QuotaDesk não lê o login do Claude e não chama a API por você.

## Privacidade

As regras são as mesmas da versão atual: sem telemetria e com os dados só no seu computador. Os dados e as preferências ficam em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`, separados da versão atual. Veja os destinos de rede em [Privacidade](privacy.md#versao-nova-tauri).
