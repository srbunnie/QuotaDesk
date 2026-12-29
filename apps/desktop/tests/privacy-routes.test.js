import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = name => readFileSync(new URL("../src-tauri/src/" + name + ".rs", import.meta.url), "utf8");

test("retired readers are absent from the IPC, catalog and verification dispatch", () => {
  for (const id of ["cursor", "kimi", "opencode"]) {
    assert.doesNotMatch(source("lib"), new RegExp("\\b" + id + "_quota\\b"));
    assert.doesNotMatch(source("provider_core"), new RegExp('id: "' + id + '"'));
    assert.doesNotMatch(source("connections"), new RegExp("crate::" + id + "::read_quota"));
  }
  assert.doesNotMatch(source("provider_core"), /id: "magnific"/);
  assert.doesNotMatch(source("mcp"), /"magnific" => Ok\(/);
});

test("Antigravity only invokes the official CLI and OpenRouter only reads documented credits", () => {
  const entry = source("antigravity").split("async fn read_local_status()")[1].split("async fn read_cli_quota")[0];
  assert.match(entry, /read_cli_quota\(/);
  assert.match(source("antigravity"), /\.args\(\["usage", "--json"\]\)/);
  assert.doesNotMatch(entry, /read_server_status/);
  assert.doesNotMatch(source("mcp"), /call_mcp_tool_json\(&client, "get-current-key"\)/);
});

test("Codex only sends the documented read methods to its app-server", () => {
  const runtime = source("codex_rpc").split("#[cfg(test)]")[0];
  const sent = [...runtime.matchAll(/"method":\s*"([^"]+)"/g)].map(match => match[1]);
  assert.deepEqual([...new Set(sent)].sort(), ["account/rateLimits/read", "account/read", "initialize", "initialized"]);
  assert.match(runtime, /"refreshToken":\s*false/);
  assert.doesNotMatch(source("codex").split("#[cfg(test)]")[0], /"method":/);
});

test("saved locations and weather preferences no longer trigger external weather requests", () => {
  assert.doesNotMatch(source("lib"), /weather::search_places\(|weather::fetch_weather_cached\(/);
  assert.doesNotMatch(source("weather"), /reqwest|open-meteo|api\.met\.no/);
});
