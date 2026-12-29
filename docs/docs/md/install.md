# Instalar

Instale o **QuotaDesk 0.6.0 para Windows** pelo instalador, pelo pacote portátil `.zip` ou pelo PowerShell. A versão 0.6.0 inclui as [cotas para agentes](agent-quotas.md) e a atualização sob demanda via MCP.

## Opções de instalação (Windows 10/11)

- **Instalador Windows (`QuotaDesk-0.6.0-win-x64-setup.exe`):** [baixe o instalador NSIS](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64-setup.exe) e execute. Instala por usuário (sem administrador), inclui o runtime WebView2 offline e registra a desinstalação limpa.
- **Instalador MSI (`QuotaDesk-0.6.0-win-x64.msi`):** [baixe o pacote MSI](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64.msi) para instalação por máquina (`perMachine`), também com WebView2 offline embutido.
- **Portátil (`.zip`):** baixe [`QuotaDesk-0.6.0-win-x64.zip`](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64.zip), extraia e abra `QuotaDesk.exe`. Deixe o `quotadesk-cli.exe` na mesma pasta: é ele que os agentes usam para [consultar as cotas](agent-quotas.md).

## Instalação em um clique (PowerShell)

Abra o PowerShell e cole:

```powershell
irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
```

O script:

1. baixa [`QuotaDesk-win-x64.zip`](https://github.com/srbunnie/QuotaDesk/releases/latest/download/QuotaDesk-win-x64.zip) em [Releases](https://github.com/srbunnie/QuotaDesk/releases/latest);
2. instala em `%LOCALAPPDATA%\Programs\QuotaDesk`;
3. cria atalhos no Menu Iniciar e na Área de Trabalho;
4. abre o painel.

## Compilar e gerar pacotes a partir do repositório

Requer Node.js e Rust (`stable` + ferramentas MSVC no Windows):

```powershell
git clone https://github.com/srbunnie/QuotaDesk.git
cd QuotaDesk/apps/desktop
npm install
npm run dev              # executa localmente em modo dev
npm run package:windows  # gera .exe, .zip portátil, -setup.exe, .msi e SHA256SUMS.txt em dist/
```

> **Edição legada (.NET 10.0 WinForms):** a versão anterior (`0.4.0`, pasta `src/QuotaDesk` / `QuotaDesk.cmd`) foi movida para branch legada de depreciação gradual e não recebe mais novos recursos.

## Atualizar

Execute o novo instalador (NSIS/MSI) ou rode o comando de instalação novamente. Preferências, banco SQLite (`quotadesk.sqlite3`) e conexões protegidas por DPAPI ficam em `%LOCALAPPDATA%\com.quotadesk.opensource.dev` e são preservados entre atualizações.

O instalador comum avisa que já existe outra versão. Deixe marcada a opção **Do not uninstall**: assim o **Iniciar com o Windows** continua ligado e os agentes que estão usando o `quotadesk-cli.exe` não são interrompidos. O comando do PowerShell também não interrompe os agentes. Antes de usar o MSI ou o ZIP, feche o `quotadesk-cli.exe`.

## "O Windows protegeu o computador"

O executável não é assinado digitalmente. Na primeira execução o Windows pode mostrar *O Windows protegeu o computador*: clique em **Mais informações › Executar assim mesmo**.

## Iniciar com o Windows

Ligue em **Configurações › Janela › Iniciar com o Windows** (disponível na versão empacotada para Windows; grava apenas no Registro do usuário atual `HKCU` e é limpo na desinstalação).

## Desinstalar

- **Instalado via NSIS / MSI:** desligue **Iniciar com o Windows**, feche o QuotaDesk e remova **QuotaDesk** em *Configurações › Aplicativos do Windows*.
- **Portátil / PowerShell:** feche o app e apague `%LOCALAPPDATA%\Programs\QuotaDesk` e os atalhos.
- Para apagar também preferências, conexões e histórico, apague `%LOCALAPPDATA%\com.quotadesk.opensource.dev` (e, se aplicável, revogue o acesso da Magnific e da OpenRouter no site de cada serviço).

## Próximo passo

[Conecte a primeira ferramenta](connect-codex.md). Codex, Claude Code, Antigravity e Figma funcionam sozinhos se você já está logado neles. O OpenRouter pede um login no navegador.
