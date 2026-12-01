# Desenvolver

Ambientes isolados, autotestes, como contribuir e como adicionar uma ferramenta nova ao QuotaDesk.

## Estrutura do código

O aplicativo principal fica em `apps/desktop` (Tauri 2 + Rust em `src-tauri` e UI em `ui/`). A versão anterior em C# .NET 10.0 WinForms fica em `src/QuotaDesk` apenas durante a transição para a branch legada de depreciação (`legacy/winforms-net10`).

| Caminho | Papel |
|---|---|
| `apps/desktop/src-tauri/src/{lib,main,startup}.rs` | entrada Tauri, instância única, bandeja, barra lateral, simulador Turing e ciclo de vida |
| `apps/desktop/src-tauri/src/{codex,claude,claude_hooks,antigravity,cursor,kimi,opencode,figma,mcp}.rs` | leitura de cotas, hooks, descoberta local e OAuth/MCP |
| `apps/desktop/src-tauri/src/{connections,profile_storage,renewals,turing}.rs` | SQLite/DPAPI, migração de perfil, avisos de renovação e protocolo serial Turing |
| `apps/desktop/ui/{index.html,loft.js,styles.css,dock.*,turing-model.js,turing-preview.*}` | interface Loft/Retrô, barra lateral minimalista, configurações e simulador Turing |
| `apps/desktop/scripts/{test-windows.ps1,package-windows.ps1}` | testes Rust e geração de `.exe`, `.zip`, `-setup.exe` e `.msi` em `dist/` |
| `src/QuotaDesk` *(legado .NET 10.0)* | código WinForms original arquivado antes da depreciação |

## Compilar, testar e empacotar

```powershell
cd apps/desktop
npm install
npm run dev              # executa em modo dev
npm run test:ui          # testes rápidos de interface (Node)
powershell -ExecutionPolicy Bypass -File .\scripts\test-windows.ps1
npm run package:windows  # gera QuotaDesk.exe, ZIP portátil e instaladores em dist/
```

Verificação de vazamentos antes de subir código:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\scan-leaks.ps1 -All
```

### Preservar a versão .NET 10.0 antes do merge na `main`

Para arquivar a versão WinForms `.NET 10.0` atual da `main` em uma branch que será depreciada posteriormente:

```powershell
git branch legacy/winforms-net10 main
git push origin legacy/winforms-net10
```

## Contribuir

Issues e pull requests são bem-vindos. Antes de abrir um PR, rode os autotestes e ative os hooks que barram chaves e dados pessoais:

```powershell
git config core.hooksPath .githooks
```

- Nunca anexe `settings.json`, arquivos `*.dat`, o `error.log` ou capturas com dados da sua conta.
- Nada de dados pessoais em arquivos versionados: em exemplos, use `C:\Users\<seu-usuario>` ou `%LOCALAPPDATA%`.
- Use o e-mail *noreply* do GitHub nos commits.

As regras completas estão no [SECURITY.md](https://github.com/srbunnie/QuotaDesk/blob/main/SECURITY.md#regras-do-reposit%C3%B3rio).

## Adicionar uma ferramenta

O passo a passo está na página **[Adicionar provedor](add-provider.md)**. O roteiro completo para agentes de código, com as regras do projeto e o esqueleto do adaptador, está no [AGENTS.md](https://github.com/srbunnie/QuotaDesk/blob/main/AGENTS.md#tutorial-adicionar-uma-ferramenta).

## Esta documentação

As páginas são escritas em Markdown em `docs/docs/md/` (português) e `docs/en/docs/md/` (inglês). Para gerar o HTML:

```powershell
python scripts/build_docs.py
```

O script usa só a biblioteca padrão do Python e gera páginas estáticas em `docs/docs/` e `docs/en/docs/`.

## Roteiro

Hoje o QuotaDesk roda só no Windows. As próximas versões levam o mesmo escritório para o Linux e o macOS: primeiro separando o núcleo sem WinForms, depois trocando o desenho para Skia. A etapa 1 não depende de Mac nem de Linux. Veja o [roteiro completo](https://github.com/srbunnie/QuotaDesk/blob/main/ROADMAP.md).
