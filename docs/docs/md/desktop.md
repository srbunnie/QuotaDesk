# Nova geração desktop (Tauri 2)

O QuotaDesk agora roda nativamente sobre Tauri 2 + Rust (`apps/desktop`), mantendo o escritório voxel, os cards e a privacidade da edição anterior, com configurações em 7 abas, visual Retrô, simulador Turing no PC e empacotamento dedicado para Windows.

> **Transição do .NET 10.0:** a edição anterior em WinForms (`.NET 10.0`, `v0.4.0`) está sendo arquivada em uma branch legada dedicada para depreciação posterior. Veja [Instalar](install.md) para os novos formatos (`.exe`, `.zip`, `-setup.exe` e `.msi`).

## O que muda

- **Configurações simples:** uma engrenagem no topo abre sete abas, com uma opção por linha e uma ação principal por conta.
- **Cotas para agentes (Windows 0.6.0 ou posterior):** Claude Code, Codex e T3 Code podem consultar quanto resta em cada conta e pedir uma leitura nova. Veja [como ligar](agent-quotas.md).
- **Resets de cota:** exibe os créditos de reset disponíveis (`↻ N resets`) e próxima expiração quando informados pela conta (como no Codex).
- **Antigravity:** consulta de cotas pela CLI oficial no Windows.
- **Barra na borda estilo notch:** abertura/recolhimento instantâneos (on/off sem atraso), anéis duplos, balão com previsão e menu no botão direito.
- **Tela Turing 3,5" personalizável + Simulador:** oculte personagens ou cabeçalho, escolha 1 a 3 providers por página, escale o texto para leitura à distância e abra o **Simulador Turing 3,5"** diretamente no computador.
- **Visual Retrô:** o escritório clássico de três mesas, com os cards originais.
- **Cota exata do Claude** pelo comando oficial do Claude Code, sem terminal aberto e sem gastar cota.

## Cabeçalho

Os botões ficam sempre à vista: avisos pendentes, som, fixar a posição, sempre no topo, atualizar (`F5`), compactar (`F11`), minimizar para a bandeja, configurações e sair. Com **Exibir menu superior** desligado, o cabeçalho some e aparece ao passar o mouse no topo.

## Configurações

| Aba | O que tem |
|---|---|
| **Contas** | estado e ação principal de cada conta, intervalo de consulta e cotas para agentes |
| **Cartões** | quais ferramentas aparecem, a ordem e quais cotas mostrar |
| **Aparência** | visual do painel, plano de fundo, animações, escala, brilho e fontes |
| **Janela** | sempre no topo, posição, início com o Windows, tamanho do painel e barra lateral |
| **Tela USB** | segunda tela de 3,5", prévia no computador e o que aparece nela |
| **Avisos** | som, pendências do Claude Code e renovação de cota |
| **Sobre** | versão, atualização e diagnóstico |

Cada opção está explicada em [Configurações](settings.md).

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

A previsão online está pausada. As janelas do escritório acompanham o relógio local.

## Barra na borda

A barra lateral fica em qualquer borda de qualquer monitor e tem dois estilos:

- **Minimalista:** uma aba preta presa à borda, inspirada no Codenotch. Recolhida, é uma faixa fina com duas barrinhas por ferramenta. Ao passar o mouse, abre com um anel por ferramenta (5 horas por fora, semanal por dentro). Sobre uma ferramenta, um balão mostra a renovação, o uso, a folga ou o ritmo e a previsão.
- **Expandido:** a lista com barras.

Clique com o botão direito para manter a barra aberta, abrir o painel, trocar de estilo, centralizar na borda ou desligar. Para mudar a barra de lugar, arraste: ela encaixa na borda mais próxima e guarda a posição.

## Claude por assinatura

A cada 5 minutos, o QuotaDesk pergunta os limites ao próprio Claude Code, com o comando oficial `/usage`. Não precisa de terminal aberto e não gasta cota. A linha de status, o cache do T3 Code e o histórico do app Claude servem de apoio. Veja [Conectar o Claude Code](connect-claude.md).

O QuotaDesk não lê o login do Claude e não chama a API por você.

## Privacidade

As regras são as mesmas da versão atual: sem telemetria e com os dados só no seu computador. Os dados e as preferências ficam em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`, separados da versão atual. Veja os destinos de rede em [Privacidade](privacy.md#rede).
