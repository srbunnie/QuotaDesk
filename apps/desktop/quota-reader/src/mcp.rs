use quotadesk_quota_reader::ReadError;
use rmcp::{
    RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData,
        Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
        Tool, ToolAnnotations,
    },
    service::RequestContext,
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

const NAME: &str = "quota_status";
const INSTRUCTIONS: &str = "Cotas das assinaturas de IA deste computador, lidas pelo QuotaDesk. Antes de delegar trabalho ou trocar de modelo, chame quota_status com compact: true. Se a decisão pedir o número de agora, use também refresh: true. A consulta é local e não gasta cota.";
const DESCRIPTION: &str = "Quanto resta das cotas de IA deste computador. 5h e 7d são o percentual restante da assinatura; balance é o saldo pré-pago em USD. Decida só com números atuais: state fresh tem todos, partial tem parte. null é sem medida, nunca zero. antigravity separa os grupos gemini e claude-gpt. account confirmed é a conta do Codex conferida; local_login é a que estiver em uso na ferramenta. collector inactive: o QuotaDesk está fechado ou não conseguiu publicar. Erro local_unavailable: acesso desligado em Configurações › Contas › Cotas para agentes. A mesma conta em dois computadores é uma cota só: não some. O resultado não autoriza gastar e não reserva cota.";

fn optional_routes<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Vec<String>>, D::Error> {
    Vec::deserialize(value).map(Some)
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default, deserialize_with = "optional_routes")]
    allow: Option<Vec<String>>,
    #[serde(default)]
    compact: bool,
    #[serde(default)]
    refresh: bool,
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": properties, "required": required,
    })
}

fn output_schema() -> Value {
    let nullable_time = json!({"type": ["string", "null"], "format": "date-time"});
    let number = json!({"type": ["number", "null"], "minimum": 0});
    let state = json!({"enum": ["fresh", "partial", "unavailable"]});
    let account = json!({"enum": ["confirmed", "local_login"]});
    let billing = json!({"enum": ["subscription", "prepaid"]});
    let full_route = object(
        json!({
            "id": {"type":"string"}, "state": state, "account": account, "billing": billing,
            "limits": {"type": "array", "items": object(json!({
                "limit_id": {"type":"string"},
                "window": {"enum": ["5h", "7d", "balance"]},
                "unit": {"enum":["percent","usd"]},
                "state": {"enum":["fresh","stale","unknown","unavailable","disabled","ambiguous"]},
                "remaining": number, "source": {"enum":["codex_app_server","claude_usage","claude_status_line",
                    "claude_t3_cache","claude_history","antigravity_cli","open_router_credits"]},
                "observed_at": nullable_time, "expires_at": nullable_time,
                "reset_at": nullable_time, "source_updated_at": nullable_time
            }), &["limit_id","window","unit","state","remaining","source",
                  "observed_at","expires_at","reset_at","source_updated_at"])}
        }),
        &["id", "state", "account", "billing", "limits"],
    );
    let mut compact = json!({
        "billing": billing, "state": state, "account": account, "expires_at": nullable_time,
    });
    compact["5h"] = number.clone();
    compact["7d"] = number.clone();
    let subscription = object(
        compact.clone(),
        &["billing", "state", "account", "expires_at", "5h", "7d"],
    );
    compact.as_object_mut().unwrap().remove("5h");
    compact.as_object_mut().unwrap().remove("7d");
    compact["balance"] = number;
    let prepaid = object(
        compact,
        &["billing", "state", "account", "expires_at", "balance"],
    );
    let collector = json!({"enum":["active","inactive"]});
    let not_refreshed = json!({"type":"array","items":{"type":"string"}});
    json!({"type":"object", "oneOf":[
        object(json!({
            "v": {"const":1}, "collector": collector, "dispatch_authorized": {"const":false},
            "domain_id": {"type":"string"}, "environment_id": {"type":"string"},
            "generated_at": {"type":"string","format":"date-time"},
            "routes": {"type":"array","items":full_route}, "not_refreshed": not_refreshed
        }), &["v","collector","dispatch_authorized","domain_id","environment_id","generated_at","routes"]),
        object(json!({
            "v":{"const":1}, "collector":collector,
            "routes":{"type":"object","additionalProperties":{"oneOf":[subscription,prepaid]}},
            "not_refreshed": not_refreshed
        }), &["v","collector","routes"]),
        object(json!({"v":{"const":1},"error":{"enum":[
            "invalid_input","scope_denied","invalid_snapshot","local_unavailable"
        ]}}), &["v","error"])
    ]})
}

struct QuotaServer;

impl ServerHandler for QuotaServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("quotadesk", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let schema = object(
            json!({
                "allow": {
                    "type": "array", "minItems": 1, "maxItems": 64, "uniqueItems": true,
                    "items": {"type":"string",
                        "pattern": "^(?:(?:codex|claude|openrouter):[A-Za-z0-9_.-]{1,64}|antigravity:[A-Za-z0-9_.-]{1,64}/(?:gemini|claude-gpt))$"},
                    "description": "Rotas a consultar. Sem o campo, consulta todas as autorizadas."
                },
                "compact": {
                    "type":"boolean", "default":false,
                    "description": "Só o essencial de cada rota: quanto resta, estado e validade. O completo traz também renovação, fonte e hora da leitura."
                },
                "refresh": {
                    "type":"boolean", "default":false,
                    "description": "Pede ao QuotaDesk uma leitura nova das rotas medidas há mais de 1 minuto e espera por ela, até 30 segundos. not_refreshed lista as que ficaram sem leitura nova: nelas vale o que state disser, e insistir antes de 1 minuto não adianta."
                }
            }),
            &[],
        );
        let mut tool = Tool::new(NAME, DESCRIPTION, schema.as_object().unwrap().clone())
            .with_annotations(
                ToolAnnotations::new()
                    .read_only(true)
                    .destructive(false)
                    .idempotent(true)
                    .open_world(false),
            );
        tool.output_schema = Some(output_schema().as_object().unwrap().clone().into());
        Ok(ListToolsResult::with_all_items(vec![tool]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.name != NAME {
            return Err(ErrorData::invalid_params("Ferramenta desconhecida", None));
        }
        let response = match serde_json::from_value::<Arguments>(Value::Object(
            request.arguments.unwrap_or_default(),
        )) {
            Ok(args) => {
                let allow = args
                    .allow
                    .as_ref()
                    .map(|routes| routes.iter().map(String::as_str).collect::<Vec<_>>());
                super::quota(allow.as_deref(), args.compact, args.refresh).await
            }
            Err(_) => Err(ReadError::InvalidInput),
        };
        let error = response.is_err();
        let (_, value) = response.unwrap_or_else(super::error_response);
        let content = vec![ContentBlock::text(value.to_string())];
        let mut result = if error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        };
        result.structured_content = Some(value);
        Ok(result.into())
    }
}

pub async fn serve() -> Result<(), ()> {
    let service = QuotaServer
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|_| ())?;
    service.waiting().await.map_err(|_| ())?;
    Ok(())
}
