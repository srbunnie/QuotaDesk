# Leitura local de cotas

O `quotadesk-cli` lê um arquivo JSON com o QuotaDesk fechado. A consulta funciona offline, sem credenciais. O comando recebe os aliases de conta e grupo autorizados para o agente.

```text
quotadesk-cli quota --allow codex:conta-local,claude:conta-local/grupo --json
```

O comando escreve uma linha JSON. A saída inclui as janelas das rotas solicitadas e sempre indica `dispatch_authorized: false`. Uma medição `fresh` com `remaining: 0` indica cota esgotada naquela janela. Uma medição `stale` conserva o valor histórico após o vencimento ou o reset. Para uma janela desconhecida, o saldo é `null`. O leitor reavalia a validade ao consultar o arquivo.

| Código | Resultado |
| --- | --- |
| `0` | Todas as rotas solicitadas têm medições atuais para todas as janelas aplicáveis |
| `2` | Argumentos inválidos |
| `3` | Escopo recusado |
| `4` | Pelo menos uma rota contém dados incompletos, vencidos ou indisponíveis |
| `5` | Arquivo ou diretório indisponível, formato inválido ou versão não suportada |

## Arquivos da instalação

O diretório `com.quotadesk.opensource.dev/quota-reader` fica sob `%LOCALAPPDATA%` no Windows, `$XDG_DATA_HOME` ou `~/.local/share` no Linux, e `~/Library/Application Support` no macOS. Mantenha o diretório e seus arquivos com acesso restrito às contas locais autorizadas. Processos com a mesma identidade do proprietário têm as permissões dessa conta.

`access.json` define o par domínio/ambiente e as rotas que o proprietário optou por publicar. Os aliases são identificadores locais sem e-mail, token ou nome de usuário do provedor.

```json
{
  "v": 1,
  "domain_id": "personal",
  "environment_id": "pc-01",
  "allowed_routes": ["codex:conta-local", "claude:conta-local/grupo"]
}
```

### Opt-in do Codex pessoal (`codex_personal`)

Para vincular a coleta local oficial do Codex (`codex_app_server`) a um alias específico sem gravar e-mail ou credenciais em `access.json`, `snapshot.json` ou na saída da CLI, adicione o bloco opcional `codex_personal` em `access.json` (compatível com a versão `v: 1`):

```json
{
  "v": 1,
  "domain_id": "personal",
  "environment_id": "pc-01",
  "allowed_routes": ["codex:conta-local", "claude:conta-local/grupo"],
  "codex_personal": {
    "route": "codex:conta-local",
    "salt": "0123456789abcdef0123456789abcdef",
    "email_sha256": "0000000000000000000000000000000000000000000000000000000000000000"
  }
}
```

Regras de configuração (use apenas valores gerados localmente; os exemplos acima são fictícios):

- O aplicativo publica somente contas ChatGPT Plus ou Pro. Uma conta de workspace (Team, Business ou Enterprise) é recusada e a rota fica `unavailable`, mesmo que o e-mail seja o configurado.
- Com o opt-in ativo e a conexão do Codex ligada, o aplicativo consulta o Codex ao iniciar e verifica a cada minuto se há nova leitura a fazer, inclusive com o painel aberto ou o Codex oculto nele. Entre duas leituras passam no máximo cerca de dois minutos, dentro da validade de 180 segundos. Desligar, editar para desligada ou remover a conexão retira o saldo do arquivo na hora; uma leitura em andamento não o traz de volta.
- `route`: alias explícito no formato `codex:<id>` (sem sufixo `/grupo`) que também deve constar em `allowed_routes`. Não use endereço de e-mail no alias.
- `salt`: string hexadecimal com pelo menos 32 caracteres (normalizada para ASCII lowercase ao calcular o hash).
- `email_sha256`: digest SHA-256 em 64 dígitos hexadecimais de `<salt_lowercase>:<email_lowercase_sem_espacos_externos>`.
- O snapshot grava apenas um token de vínculo derivado com separação de domínio (nunca o e-mail, o salt nem o hash configurado). Esse marcador interno é validado pela CLI contra o `access.json` atual e nunca aparece na resposta JSON da CLI.
- Se `codex_personal` for alterado ou removido, ou se uma rota `codex_app_server` não apresentar marcador válido para o vínculo atual, a CLI devolve a rota como `unavailable` sem expor saldos.
- A publicação de `publish_codex` grava as janelas `5h` e `7d` separadamente (`billing: "subscription"`, `unit: "percent"`, TTL de 180s a partir de `observed_at`, `0` preservado, janela ausente como `unknown`, `reset_at` preservado apenas quando `>= observed_at`). Em `Stale`, mantém a última leitura válida do mesmo vínculo com os timestamps originais; em `Unavailable`, invalida os valores anteriores do vínculo.

`snapshot.json` usa o mesmo domínio e ambiente. Cada rota tem `id`, `billing` e `limits`. Cada limite tem `limit_id`, `window`, `unit`, `state` e `source`. O `cycle_id`, quando disponível, identifica o ciclo da janela. As medições numéricas incluem `remaining`, `observed_at` e `expires_at`. Use timestamps RFC 3339. `reset_at` informa o próximo reset conhecido, que deve ser igual ou posterior a `observed_at`. `source_updated_at` identifica a data da medição na origem quando disponível. Reutilize `limit_id` entre rotas apenas quando ambas descrevem o mesmo limite e trazem os mesmos dados. O coletor deve incluir as janelas esperadas com estado `unknown` quando faltar uma medição para elas.

Os módulos `publish_snapshot` e `publish_codex` substituem o arquivo atomicamente mantendo apenas rotas autorizadas com vínculo válido e descartando rotas revogadas ou projeções de vínculos antigos. Revogar o acesso ou alterar `codex_personal` bloqueia imediatamente novas consultas pela CLI. Revogar a leitura direta do arquivo também requer remover ou substituir o snapshot existente e aplicar as permissões do sistema operacional.

## Build e testes

```text
cargo build --locked --manifest-path apps/desktop/quota-reader/Cargo.toml
cargo test --locked --manifest-path apps/desktop/quota-reader/Cargo.toml
```
