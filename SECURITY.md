# Segurança

## Como reportar uma vulnerabilidade

Não abra uma issue pública. Use **Security › Report a vulnerability** neste repositório (aviso privado do GitHub), descrevendo o problema, como reproduzir e o impacto. A resposta inicial costuma sair em poucos dias.

## Escopo

O QuotaDesk roda só na máquina do usuário. Os pontos mais sensíveis são:

- o receptor local de hooks em `127.0.0.1:32871`;
- o retorno do login OAuth (porta local temporária) e tokens da Magnific, OpenRouter e chave Admin/Analytics da Anthropic protegidos com **Windows DPAPI** no banco local em `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3` (ou `%LOCALAPPDATA%\AIUsageMonitor` em versões legadas `.NET 10.0`);
- o histórico agregado local em `quotadesk.sqlite3` (tabela `usage_history`: data/hora da leitura, provedor, nome da janela de cota, percentual, valor em US$/créditos e renovação; só leituras novas, retidas por 90 dias — nunca recebe prompts, respostas ou payloads brutos);
- a leitura somente leitura, ao abrir **Histórico de uso…** no Codex, do banco local `%USERPROFILE%\.codex\state_*.sqlite`: só modelo, provedor do modelo, contador de tokens e datas das threads; títulos, mensagens e pastas nunca são consultados e os totais não são gravados;
- a leitura do servidor local do Antigravity (via processo ou arquivos de descoberta `daemon/*.json`, token mantido somente em memória) e, como reserva, o comando oficial `agy usage --json` (somente leitura);
- a leitura opcional do cache local do T3 Code (`%USERPROFILE%\.t3\caches\claudeAgent.json`), ativada pelo usuário: só a seção de limites é lida, o resto do arquivo é ignorado e nada é escrito lá;
- o botão **Configurar linha de status**, que altera `%USERPROFILE%\.claude\settings.json` (no macOS, `~/.claude/settings.json`) somente por ação do usuário, preserva os hooks e não substitui uma linha de status personalizada;
- a verificação de atualização (**Configurações › Sobre**), que consulta a última release pública em `api.github.com` só quando o usuário clica, sem enviar identificador.

## Dependências e análise de código

- **Dependabot** acompanha NuGet (versão .NET 10.0), Cargo e npm (app Tauri) e GitHub Actions toda semana; alertas de segurança viram PR automático quando há correção.
- **CodeQL** (`.github/workflows/codeql.yml`) analisa C#, JavaScript/TypeScript e Rust em todo push e PR para a `main` e uma vez por semana, com resultado em **Security › Code scanning**. As ações do workflow são fixadas por commit.
- **Secret scanning** e **push protection** ficam ligados no repositório; o `leak-scan` completa com regras próprias (veja abaixo).
- Alerta conhecido: `glib` (GHSA-wrw7-89jp-8q8g, `glib::VariantStrIter`) vem da cadeia GTK do Tauri, usada só no Linux; não faz parte do build do Windows. Foi resolvido com a atualização para o Tauri 2.13, que traz `glib` 0.22.

## Nunca publique credenciais

Bancos locais e arquivos auxiliares do SQLite (`*.db`, `*.sqlite*`) também são ignorados pelo Git e bloqueados pelo scanner de leaks.

Ao abrir issues ou PRs, não anexe `settings.json`, arquivos `*.dat`, o `error.log` nem capturas que mostrem tokens, e-mails ou caminhos pessoais. Esses arquivos ficam fora do repositório por padrão (`.gitignore`).

## Regras do repositório

Nada que dê acesso a uma conta, nem dado que identifique quem contribui, entra no Git. Em vários níveis:

| Camada | O que barra |
|---|---|
| `.gitignore` | Configuração local, `.env`, chaves (`*.pem`, `*.pfx`, `id_rsa*`…), tokens, `*.dat` do DPAPI, logs, despejos de memória (`*.dmp`) e capturas de rede (`*.har`), pacotes de build. |
| `.githooks/pre-commit` | Roda `scripts/scan-leaks.ps1` nas linhas que vão entrar no commit: chaves de API (Anthropic, OpenAI, OpenRouter, GitHub, AWS, Google…), chaves privadas, JWT, `Bearer` literal, senha atribuída no código, caminhos `C:\Users\<nome>`, e-mails, tipos de arquivo proibidos, arquivos acima de 10 MB e autor sem o e-mail *noreply* do GitHub. |
| `.githooks/pre-push` | Repete a verificação nos arquivos versionados e em cada commit que ainda não está no GitHub, inclusive tags e branches antigas enviadas por engano. |
| CI (`leak-scan`) | A mesma verificação em todo push e PR, no histórico inteiro. |
| GitHub | Secret scanning e push protection ligados no repositório. |

Ative os hooks uma vez por clone:

```powershell
git config core.hooksPath .githooks
```

Para verificar à mão: `scripts\scan-leaks.ps1` (stage), `-All` (arquivos versionados e novos não ignorados do checkout, incluindo Rust/TOML) ou `-History` (todos os commits locais).

**Termos pessoais.** Seu nome, seu usuário do Windows ou sua empresa não podem estar numa lista pública. Coloque-os, um por linha, em `.git/info/leak-scan-denylist.txt`, que nunca é enviado. No CI, o mantenedor guarda a mesma lista no segredo `LEAK_SCAN_DENYLIST`. O relatório só mostra o arquivo e a linha, nunca o termo.

**E-mail.** Use o endereço *noreply* do GitHub (`ID+usuario@users.noreply.github.com`) no `git config user.email` deste repositório e ative *Block command line pushes that expose my email* em GitHub › Settings › Emails.

**Falsos positivos.** Um exemplo propositalmente falso (em teste ou documentação) pode levar o marcador `leak-scan:allow` na mesma linha. Nunca use o marcador para uma chave de verdade.

**Se algo vazar.** Revogue a chave na hora, no painel do serviço. Apagar o commit não basta: o que chegou ao GitHub pode ter sido copiado. Depois limpe o histórico e avise pelo canal privado acima.

---

## English

### Reporting a vulnerability

Don't open a public issue. Use **Security › Report a vulnerability** in this repository (GitHub private advisory). Describe the problem, how to reproduce it and its impact. You'll usually get a first reply within a few days.

### Scope

QuotaDesk runs only on the user's machine. The most sensitive parts are:

- the local hook receiver on `127.0.0.1:32871`;
- the OAuth login callback (temporary local port) and Magnific, OpenRouter and Anthropic API credentials, encrypted with **Windows DPAPI** in `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3` (or legacy `%LOCALAPPDATA%\AIUsageMonitor` on older `.NET 10.0` builds);
- the local aggregated history in `quotadesk.sqlite3` (`usage_history` table: reading time, provider, quota window name, percentage, US$/credit amount and reset time; fresh readings only, kept for 90 days — it never receives prompts, replies or raw payloads);
- the read-only read, when **Usage history…** is opened for Codex, of the local `%USERPROFILE%\.codex\state_*.sqlite` database: only model, model provider, token counter and thread dates; titles, messages and folders are never queried and the totals are not saved;
- reading Antigravity's local server (discovery files in memory only, never saved to disk or logs) and, as a fallback, the official `agy usage --json` command (read-only);
- the optional read of T3 Code's local cache (`%USERPROFILE%\.t3\caches\claudeAgent.json`), turned on by the user: only the limits section is read, the rest of the file is ignored and nothing is written there;
- the **Configure status line** button, which edits `%USERPROFILE%\.claude\settings.json` (`~/.claude/settings.json` on macOS) only on user action, keeps hooks and never replaces a custom status line;
- the update check (**Settings › About**), which asks `api.github.com` for the latest public release only when the user clicks, sending no identifier.

### Dependencies and code analysis

- **Dependabot** watches NuGet (.NET 10.0 edition), Cargo and npm (Tauri app) and GitHub Actions every week; security alerts become automatic PRs when a fix exists.
- **CodeQL** (`.github/workflows/codeql.yml`) analyses C#, JavaScript/TypeScript and Rust on every push and PR to `main` and once a week, with results in **Security › Code scanning**. The workflow actions are pinned by commit.
- **Secret scanning** and **push protection** are on for the repository; `leak-scan` adds its own rules (see below).
- Known alert: `glib` (GHSA-wrw7-89jp-8q8g, `glib::VariantStrIter`) comes from Tauri's GTK chain, used on Linux only, and is not part of the Windows build. It was resolved by upgrading to Tauri 2.13, which brings `glib` 0.22.

### Never publish credentials

In issues and PRs, don't attach `settings.json`, `*.dat` files, `error.log` or screenshots showing tokens, e-mails or personal paths. These files are kept out of the repository by default (`.gitignore`).

### Repository rules

Nothing that grants access to an account, and no data that identifies a contributor, goes into Git. Several layers enforce this:

| Layer | What it blocks |
|---|---|
| `.gitignore` | Local config, `.env`, keys (`*.pem`, `*.pfx`, `id_rsa*`…), tokens, DPAPI `*.dat` files, logs, memory dumps (`*.dmp`), network captures (`*.har`), build packages. |
| `.githooks/pre-commit` | Runs `scripts/scan-leaks.ps1` on the lines being committed: API keys (Anthropic, OpenAI, OpenRouter, GitHub, AWS, Google…), private keys, JWTs, literal `Bearer` tokens, passwords assigned in code, `C:\Users\<name>` paths, e-mails, forbidden file types, files over 10 MB and an author without the GitHub *noreply* e-mail. |
| `.githooks/pre-push` | Repeats the check on tracked files and on every commit not yet on GitHub, including tags and old branches pushed by mistake. |
| CI (`leak-scan`) | The same check on every push and PR, across the whole history. |
| GitHub | Secret scanning and push protection turned on for the repository. |

Turn on the hooks once per clone:

```powershell
git config core.hooksPath .githooks
```

To check by hand: `scripts\scan-leaks.ps1` (staged changes), `-All` (tracked and new non-ignored checkout files, including Rust/TOML) or `-History` (all local commits).

**Personal terms.** Your name, Windows user name or company can't be in a public list. Put them, one per line, in `.git/info/leak-scan-denylist.txt`, which is never pushed. In CI, the maintainer keeps the same list in the `LEAK_SCAN_DENYLIST` secret. The report only shows the file and line, never the term.

**E-mail.** Use your GitHub *noreply* address (`ID+username@users.noreply.github.com`) in this repository's `git config user.email`, and turn on *Block command line pushes that expose my email* in GitHub › Settings › Emails.

**False positives.** A deliberately fake example (in a test or in docs) can carry the `leak-scan:allow` marker on the same line. Never use the marker for a real key.

**If something leaks.** Revoke the key right away in the service's dashboard. Deleting the commit isn't enough: whatever reached GitHub may have been copied. Then clean the history and report it through the private channel above.
