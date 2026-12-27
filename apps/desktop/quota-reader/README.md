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

`snapshot.json` usa o mesmo domínio e ambiente. Cada rota tem `id`, `billing` e `limits`. Cada limite tem `limit_id`, `window`, `unit`, `state` e `source`. O `cycle_id`, quando disponível, identifica o ciclo da janela. As medições numéricas incluem `remaining`, `observed_at` e `expires_at`. Use timestamps RFC 3339. `reset_at` informa o próximo reset conhecido, que deve ser igual ou posterior a `observed_at`. `source_updated_at` identifica a data da medição na origem quando disponível. Reutilize `limit_id` entre rotas apenas quando ambas descrevem o mesmo limite e trazem os mesmos dados. O coletor deve incluir as janelas esperadas com estado `unknown` quando faltar uma medição para elas.

O módulo `publish_snapshot` recebe medições preparadas por um único coletor local e substitui o arquivo de uma vez, mantendo apenas as rotas autorizadas. Nesta etapa os testes usam dados sintéticos. A ligação com os coletores, a distribuição do executável com o aplicativo e a exposição por MCP dependem de integração posterior. Revogar o acesso pela configuração bloqueia imediatamente novas consultas pela CLI. Revogar a leitura direta do arquivo também requer remover ou substituir o snapshot existente e aplicar as permissões do sistema operacional.

## Build e testes

```text
cargo build --locked --manifest-path apps/desktop/quota-reader/Cargo.toml
cargo test --locked --manifest-path apps/desktop/quota-reader/Cargo.toml
```
