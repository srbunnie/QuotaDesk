# Fase 1 — comparação local de runtime

**Data:** 2026-11-25
**Host:** Windows x64 (PC de trabalho)
**Finalidade:** comparar os protótipos Avalonia, Tauri 2 e Electron como MVPs funcionais. A interface é deliberadamente simples e serve para exercitar uma janela, menu de bandeja e um ciclo de desenho sintético; não representa uma proposta visual final nem o conteúdo da tela Turing.

## Método

- Protótipos Release com janela de 1120×820, conteúdo estático equivalente e menu de bandeja.
- Três execuções por stack e modo. Cada execução aqueceu por 20 s e foi amostrada por cerca de 55–60 s, em intervalos de 5 s.
- A tabela usa a mediana das três médias por execução. CPU é percentagem do host e da capacidade de um núcleo lógico, somando a árvore inteira do processo.
- Memória privada e working set também somam os processos descendentes. Isso inclui os processos do WebView2 no Tauri e Chromium/Node no Electron.
- A simulação de pixels produz frames RGB565 320×480, compara blocos de 16 px e atualiza um canvas a 8 Hz. Ela não contém os desktops voxel/Loft reais, não abre COM3 e não envia bytes ao dispositivo. É apenas um microbenchmark de composição/conversão/diff, não um teste final de compatibilidade ou desempenho do display.

## Resultados

| Framework | Modo | CPU mediana (host / 1 núcleo) | Memória privada média | Working set médio | Maior privada mediana | Processos |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Avalonia | Ocioso | <0,01% / <0,01% | 142 MiB | 157 MiB | 142 MiB | 1 |
| Tauri 2 | Ocioso | <0,01% / <0,01% | 179 MiB | 338 MiB | 180 MiB | 7 |
| Electron | Ocioso | <0,01% / <0,01% | 150 MiB | 292 MiB | 159 MiB | 4 |
| Avalonia | Turing simulado | <0,01% / <0,01% | 132 MiB | 147 MiB | 136 MiB | 1 |
| Tauri 2 | Turing simulado | <0,01% / <0,01% | 188 MiB | 354 MiB | 193 MiB | 7 |
| Electron | Turing simulado | <0,01% / <0,01% | 166 MiB | 313 MiB | 169 MiB | 4 |

Os percentuais são a mediana arredondada a duas casas. Um resultado exibido como `<0,01%` significa que o coletor não tinha precisão para distinguir os protótipos nessa carga; não prova que o uso seja zero nem que tenham CPU idêntica. Os maiores picos de working set foram 180 MiB (Avalonia ocioso), 364 MiB (Tauri ocioso) e 314 MiB (Electron simulado).

Houve uma amostra atípica do Tauri com 606 MiB de memória privada e 15 processos, contra 161–192 MiB e sete processos nas outras execuções. Ela está preservada em `results.csv`; a mediana das três evita que um evento isolado domine a comparação, mas essa variação exige nova coleta em um ambiente limpo.

## Leitura para a decisão

- **Avalonia:** teve a menor memória privada medida e apenas um processo no spike. Continua sendo a referência de eficiência para essa carga simples, mas o ensaio não incluiu o renderer voxel real nem instalação nos outros sistemas.
- **Tauri:** combina UI em tecnologia web com um núcleo local em Rust, adequado à edição assistida por agentes e ao controle de serial/SQLite num só backend. O working set medido é maior por conta dos processos WebView2, mas o maintainer considera esta faixa aceitável; deve seguir como primeiro candidato à próxima spike, lado a lado com Avalonia.
- **Electron:** teve memória privada entre Avalonia e Tauri, com working set e número de processos maiores que Avalonia. Empacotar Chromium/Node aumenta o tamanho distribuído; o arquivo `electron.exe` sozinho tem 239 MiB e não representa a distribuição inteira. Entre os dois frameworks web, os dados atuais favorecem testar Tauri antes de Electron.
- Nesta carga ociosa e no render sintético, CPU não diferencia os frameworks. Não há base para decidir por CPU nem para afirmar o custo do envio serial real.

## Compatibilidade potencial com a tela Turing 3,5 polegadas

O display deve mostrar somente os desktops voxel/Loft existentes, sem o futuro dashboard de custo/tokens/limites. O suporte é tecnicamente viável nos três caminhos, mas não está validado fora do Windows nem em hardware real:

| Stack | Caminho provável | Pontos por validar |
| --- | --- | --- |
| Avalonia | Manter composição RGB565/diff e mover I/O para adaptador .NET com `System.IO.Ports`. | Enumeração do CH340 em `/dev/tty*` e `/dev/cu.*`, permissões Linux, linhas RTS/DTR, reconexão e taxa real em macOS/Linux. |
| Tauri | Implementar composição/diff e I/O em Rust com `serialport`; expor comandos/eventos mínimos à UI. | Permissões Tauri, grupos/udev Linux, caminho de dispositivo macOS, linhas de controle e build em cada SO. |
| Electron | Manter UI em JS e executar I/O no processo principal com `serialport` (Node-API). | Módulo nativo por arquitetura/versão Electron, permissões Linux, seleção de `/dev/cu.*`, isolamento do renderer e reconexão. |

Manter 320×480, RGB565, 115200 baud, buffer de frames, diff de tiles e limiar para full-frame num contrato independente da UI. Fazer composição do Loft fora da thread de UI, writes serializados e nenhuma escrita se o conteúdo não mudou. A descoberta não deve depender do Registry: procurar VID/PID/metadados quando disponíveis e oferecer seleção manual do dispositivo. No Linux, documentar o acesso ao dispositivo serial conforme distribuição; nunca pedir `sudo` para uso normal. A tela não deve receber dados ou painéis do dashboard futuro.

## Limitações

- São medições de protótipos Windows, não da aplicação completa. O runtime .NET já está instalado; Avalonia foi medido como framework dependente do runtime.
- Tauri e Electron usam o ambiente WebView/Chromium disponível nesta máquina. macOS e Linux usam runtimes diferentes e precisam de execução nativa.
- A simulação não renderiza os voxels nem acessa o cabo, driver, display ou tempo físico de transmissão (~1,9 s para frame cheio na taxa registrada pelo app atual). O consumo do renderer real da cena precisa ser comparado em cada stack.
- Não foram comparados cold start, refresh de provider, desenho intensivo, animações, consumo durante transmissão serial, consumo de bateria nem pressão de memória de longo prazo.
- Não houve rede, telemetria, credenciais ou leitura/escrita de dados do usuário. A única comunicação externa foi o acesso explícito a APIs oficiais para consultar documentação técnica.

## Fontes técnicas

- [SerialPort no .NET](https://learn.microsoft.com/en-us/dotnet/api/system.io.ports.serialport)
- [Node SerialPort: plataformas suportadas](https://serialport.io/docs/next/guide-platform-support/)
- [Rust `serialport`: plataformas](https://docs.rs/crate/serialport/latest/source/doc/platforms.md)
- [Plugin Tauri SerialPort](https://docs.rs/crate/tauri-plugin-serialport/latest)
- [Avalonia TrayIcon e diferenças por desktop Linux](https://docs.avaloniaui.net/docs/controls/navigation/trayicon/)
- [Dependências de pacote Debian Tauri, incluindo appindicator](https://v2.tauri.app/distribute/debian/)
