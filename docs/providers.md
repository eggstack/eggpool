# Provider Catalog

EggPool supports multiple upstream AI providers behind a unified API. This document describes the provider roster, their status, and how to configure them.

## Provider Status Definitions

| Status | Meaning |
|--------|---------|
| `verified` | Bundled profile with API-key auth and endpoints confirmed working |
| `experimental` | Bundled profile present and reviewed, but live verification is still required before production use |
| `unverified` | Bundled profile present but not yet tested against live endpoints |

`live-verification-required` is an example-only marker used by commented
blocks in `rust/config.example.toml`. It is not a bundled profile status: those
blocks are not returned by `eggpool connect list` and are not offered by the
console or member provider pickers.

## Verified Providers

These providers have clean API-key auth and implement one or more of EggPool's
supported upstream wire surfaces. They are safe to configure with real API
keys unless noted otherwise.

| Provider | ID | Base URL | Protocols | Auth | API Key Env |
|----------|----|----------|-----------|------|-------------|
| OpenCode Go | `opencode-go` | `https://opencode.ai/zen/go/v1` | OpenAI + Anthropic | Bearer (Chat/Responses), `x-api-key` (Messages) | `API_KEY` |
| OpenAI | `openai` | `https://api.openai.com/v1` | OpenAI | Bearer | `OPENAI_API_KEY` |
| Anthropic | `anthropic` | `https://api.anthropic.com/v1` | Anthropic | API Key (`x-api-key`) | `ANTHROPIC_API_KEY` |
| OpenRouter | `openrouter` | `https://openrouter.ai/api/v1` | OpenAI | Bearer | `OPENROUTER_API_KEY` |
| DeepSeek | `deepseek` | `https://api.deepseek.com` | OpenAI + Anthropic | Bearer | `DEEPSEEK_API_KEY` |
| Together AI | `together` | `https://api.together.ai/v1` | OpenAI | Bearer | `TOGETHER_API_KEY` |
| Fireworks AI | `fireworks` | `https://api.fireworks.ai/inference/v1` | OpenAI | Bearer | `FIREWORKS_API_KEY` |
| Groq | `groq` | `https://api.groq.com/openai/v1` | OpenAI | Bearer | `GROQ_API_KEY` |
| DeepInfra | `deepinfra` | `https://api.deepinfra.com/v1/openai` | OpenAI | Bearer | `DEEPINFRA_TOKEN` |
| Google Gemini | `gemini` | `https://generativelanguage.googleapis.com/v1beta/openai` | OpenAI | Bearer | `GEMINI_API_KEY` |
| xAI | `xai` | `https://api.x.ai/v1` | OpenAI | Bearer | `XAI_API_KEY` |
| Mistral | `mistral` | `https://api.mistral.ai/v1` | OpenAI | Bearer | `MISTRAL_API_KEY` |
| SiliconFlow | `siliconflow` | `https://api.siliconflow.cn/v1` | OpenAI | Bearer | `SILICONFLOW_API_KEY` |
| Alibaba Qwen | `alibaba` | `https://dashscope.aliyuncs.com/compatible-mode/v1` | OpenAI | Bearer | `ALIBABA_API_KEY` |
| Ollama (local) | `ollama-local` | `http://localhost:11434/v1` | OpenAI | None | N/A |
| LM Studio (local) | `lmstudio-local` | `http://localhost:1234/v1` | OpenAI | None | N/A |
| llama.cpp (local) | `llamacpp-local` | `http://localhost:8080/v1` | OpenAI | None | N/A |
| vLLM (local) | `vllm-local` | `http://localhost:8000/v1` | OpenAI | None | N/A |
| LocalAI (local) | `localai-local` | `http://localhost:8080/v1` | OpenAI | None | N/A |

## Experimental Providers

These bundled providers are present and reviewed but require live verification
before production use. Validate the configuration and refresh the provider
catalog with the native CLI:

```bash
set -a; source .env; set +a
eggpool --config config.toml check-config
eggpool --config config.toml models refresh
```

| Provider | ID | Base URL | Protocols | Notes |
|----------|----|----------|-----------|-------|
| MiniMax International | `minimax` | `https://api.minimax.io` | OpenAI + Anthropic | Origin base with explicit `/v1/...` and `/anthropic/v1/...` surfaces; live model discovery via `/v1/models` |
| MiniMax China | `minimax-cn` | `https://api.minimaxi.com/v1` | OpenAI | Live verification required before production use |
| Google Gemini (native) | `gemini-native` | `https://generativelanguage.googleapis.com/v1beta` | Gemini Interactions + generateContent | Native `x-goog-api-key`; verify model access with a live key |

## Unverified Providers

These bundled providers have reviewed connection shapes but have not been
tested against live endpoints.

| Provider | ID | Base URL | Protocols | Auth | API Key Env |
|----------|----|----------|-----------|------|-------------|
| Meta Model API | `meta` | `https://api.meta.ai/v1` | OpenAI + Anthropic | Bearer | `META_API_KEY` |
| Moonshot AI | `moonshot` | `https://api.moonshot.ai` | OpenAI + Anthropic | Bearer | `MOONSHOT_API_KEY` |
| Z.ai | `zai` | `https://api.z.ai` | OpenAI + Anthropic | Bearer | `ZAI_API_KEY` |
| Custom compatible | `custom-compatible` | operator-configured | operator-configured | None | N/A |

## Example-Only Providers (Not Bundled)

These providers appear only as commented blocks in `rust/config.example.toml`.
They are not bundled profiles: `eggpool connect list` and the console and member
provider pickers do not offer them until a later roster milestone. Each block
keeps its example-only verification marker.

| Provider | ID | Base URL | Notes |
|----------|----|----------|-------|
| Novita AI | `novita` | `https://api.novita.ai/openai/v1` | Commented example; live verification required |
| GeneralCompute | `generalcompute` | `https://api.generalcompute.com/v1` | Commented example; live verification required |
| NeuralWatt | `neuralwatt` | `https://api.neuralwatt.com/v1` | Commented example; live verification required |
| Ollama (cloud) | `ollama-cloud` | `https://ollama.com/v1` | Commented example; live verification required |
| Cerebras | `cerebras` | `https://api.cerebras.ai/v1` | Commented example; live verification required |
| SambaNova Cloud | `sambanova` | `https://api.sambanova.ai/v1` | Commented example; live verification required |
| Hyperbolic | `hyperbolic` | `https://api.hyperbolic.ai/inference/v1` | Commented example; live verification required |
| Featherless AI | `featherless` | `https://api.featherless.ai/v1` | Commented example; live verification required |

Providers without a bundled template can still be added via the
"Custom compatible endpoint" option in `eggpool connect`. A generic base URL
alone does not justify a template; bundled entries are reserved for providers
with nontrivial contracts (custom auth, headers, paths, or protocol quirks)
or well-known local runtimes.

## Configuration

### Interactive Setup (Recommended)

```bash
# List available providers
eggpool connect list

# Connect to a provider (interactive; walks through credentials and validation)
eggpool connect
```

A granted member can add one bundled-provider account from My account, and an
administrator can add one with `eggpool users upstream add`. The key is written
only to the config-adjacent `.env` as `api_key_env`. SQLite stores the
secret-free binding. The account is selectable only by that user. An account
with no binding stays shared. Members cannot supply a URL, proxy, header, or
weight. Amazon Bedrock is not a bundled provider and cannot be added this way.

### Manual Configuration

Add a provider block to `config.toml`:

```toml
[providers.groq]
id = "groq"
base_url = "https://api.groq.com/openai/v1"
protocols = ["openai"]

[[providers.groq.accounts]]
name = "default"
api_key_env = "GROQ_API_KEY"

[providers.groq.auth]
mode = "bearer"

# Require the upstream protocol terminal marker (the default).
# stream_completion_policy = "strict"
```

Set the API key in your environment or `.env` file:

```bash
export GROQ_API_KEY="gsk_..."
```

`stream_completion_policy` is provider-bound and controls clean upstream EOF:
`strict` requires the native surface terminal (`[DONE]`, `message_stop`, a
Responses terminal event, `interaction.completed`, or Gemini `finishReason`);
`compatible` allows markerless completion only when a complete usage signal is present; and
`permissive_observe` preserves that compatibility behavior while exposing the
missing-marker diagnostic. Use compatibility modes only for a named provider
whose terminal convention has been verified. A stream with payload but no
valid terminal evidence is otherwise recorded as an incomplete/midstream
failure and never emits a synthetic client terminal marker.

### Wire-surface candidates

`ProtocolName` values (`openai` and `anthropic`) describe compatibility
families; they do not identify a concrete upstream endpoint. Providers may
declare candidate wire surfaces with their own path, optional streaming path,
priority, auth shape, additive static headers, and opt-in remote-compaction
capability:

```toml
[providers.example.wire_surfaces.openai_responses]
path_template = "/responses"
priority = 90
# Opt-in historical compact support only; both keys are required together.
# supports_remote_compaction_v1 = true
# compact_path_template = "/responses/compact"
# Current v2 trigger support; default false, Responses surfaces only.
# supports_remote_compaction_v2 = false

[providers.example.wire_surfaces.openai_responses.auth]
mode = "bearer"
```

The only supported path placeholder is `{model}`. It is URL-quoted before
composition, which supports endpoints such as
`/models/{model}:generateContent` without accepting arbitrary expressions.
When `wire_surfaces` is omitted, EggPool synthesizes Chat Completions,
Responses, and Anthropic Messages candidates from the existing `protocols`,
`openai_path`, `responses_path`, and `anthropic_path` fields. The bundled
`providers/_wire_profiles.toml` file supplies the closed codec registry and
low-authority exact model hints; hints are ignored when a provider does not
declare the hinted surface.

Surface-specific auth renders the same configured account key through one
selected header shape, so a provider such as OpenCode Go need not send both
`Authorization` and `x-api-key` on every request. Account credentials are not
stored in wire profiles. Runtime preference learning is bounded and reactive.
A completed request can refresh the preferred declared surface in memory.
Alternate-surface discovery is admitted through one provider/model single-flight
and a provider-wide gate that applies only to abnormal discovery submissions;
followers share the wire decision, never a model response. Rate pressure stops
discovery without invalidating the candidate. Alternate-surface retries require
an explicit deterministic failure-effects decision and share the request's
existing retry budget. No background endpoint probes are performed.

Live provider validation is intentionally separate from ordinary CI. For the
current OpenCode Go path/surface matrix and the isolated temporary-state test
command, see [Live Wire-Surface Verification](live-wire-e2e.md). A provider
hint remains revocable runtime preference even when it was checked against
the current provider documentation.

OpenCode Go's current documented endpoint table places GPT 5.6 Luna and Muse
Spark 1.2/1.3 Contributor on Responses, current GLM/Kimi/DeepSeek/MiMo models
on Chat Completions, and MiniMax M3/M2.7/M2.5 on Anthropic Messages. EggPool
ships these as revocable exact hints, not provider-specific dispatch logic.

The native Gemini template exposes both `/interactions` and
`/models/{model}:generateContent` (with `:streamGenerateContent?alt=sse` for
streams). The Interactions codec sends `store = false`; neither native surface
persists EggPool conversation state.

### Anthropic-Specific Configuration

Anthropic uses `api_key` auth mode (not `bearer`) and requires a version header:

```toml
[providers.anthropic]
id = "anthropic"
base_url = "https://api.anthropic.com/v1"
protocols = ["anthropic"]
anthropic_path = "/messages"

[[providers.anthropic.accounts]]
name = "default"
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.auth]
mode = "api_key"
header = "x-api-key"

[[providers.anthropic.headers]]
name = "anthropic-version"
value = "2023-06-01"
```

### MiniMax International (OpenAI and Anthropic Surfaces)

The bundled `minimax` profile uses the MiniMax API origin
`https://api.minimax.io` and declares three explicit wire surfaces:

- OpenAI Chat Completions at `POST https://api.minimax.io/v1/chat/completions`
  with `Authorization: Bearer`
- OpenAI Responses at `POST https://api.minimax.io/v1/responses` with
  `Authorization: Bearer`
- Anthropic Messages at
  `POST https://api.minimax.io/anthropic/v1/messages` with `x-api-key` and
  `anthropic-version: 2023-06-01`

Live model discovery is `GET https://api.minimax.io/v1/models`. The optional US
host `api-us.minimax.io` is a regional variant and is not part of this bundled
default; override `base_url` explicitly if you need it.

```toml
[providers.minimax]
id = "minimax"
base_url = "https://api.minimax.io"
protocols = ["openai", "anthropic"]
models_method = "GET"
models_path = "/v1/models"

[[providers.minimax.accounts]]
name = "default"
api_key = "sk-your-minimax-key"

[providers.minimax.auth]
mode = "bearer"

[providers.minimax.wire_surfaces.openai_chat_completions]
path_template = "/v1/chat/completions"
priority = 100

[providers.minimax.wire_surfaces.openai_responses]
path_template = "/v1/responses"
priority = 90

[providers.minimax.wire_surfaces.anthropic_messages]
path_template = "/anthropic/v1/messages"
priority = 100

[providers.minimax.wire_surfaces.anthropic_messages.auth]
mode = "api_key"
header = "x-api-key"

[[providers.minimax.wire_surfaces.anthropic_messages.headers]]
name = "anthropic-version"
value = "2023-06-01"

[providers.minimax.models_endpoint]
method = "GET"
path = "/v1/models"
required = true
```

The Anthropic Messages composed URL remains
`https://api.minimax.io/anthropic/v1/messages`, sent with
`x-api-key: <token-plan-key>` and `anthropic-version: 2023-06-01`. The OpenAI
surfaces compose under the same origin and use `Authorization: Bearer`; they do
not carry the Anthropic version header. Live model discovery fetches the
catalog from `https://api.minimax.io/v1/models` using the provider's documented
listing. No static seeds ship with the international template; the provider
already accepts the anthropic value produced by the family mapping, and live
discovery is the source of truth.

`minimax-cn` (China console) is intentionally configured as plain
OpenAI Chat Completions-compatible in the bundled template because the China endpoint
family and auth shape have not been confirmed against `api.minimaxi.com`.
Do not assume parity with the international multi-surface
template without live testing. `minimax-cn` ships with
`[[providers.minimax-cn.static_models]]` rows pinning `MiniMax-M3`,
`MiniMax-M2.7`, and `MiniMax-M2.5` to `protocol = "openai"` so the
global `FAMILY_PROTOCOLS["minimax-"] = "anthropic"` mapping does not
clear the protocol at the provider constraint check. Route MiniMax
through `minimax-cn` on `/v1/chat/completions` (OpenAI), not
`/v1/messages`.

### Endpoint routing by MiniMax provider

| Provider            | Surface                  | Base URL                            | Endpoint                     | Auth style                   |
| ------------------- | ------------------------ | ----------------------------------- | ---------------------------- | ---------------------------- |
| `minimax`           | OpenAI Chat Completions  | `https://api.minimax.io`            | `POST /v1/chat/completions`   | `Bearer`                     |
| `minimax`           | OpenAI Responses         | `https://api.minimax.io`            | `POST /v1/responses`          | `Bearer`                     |
| `minimax`           | Anthropic Messages       | `https://api.minimax.io`            | `POST /anthropic/v1/messages` | `x-api-key` + `anthropic-version` |
| `minimax-cn`        | OpenAI Chat Completions  | `https://api.minimaxi.com/v1`        | `POST /chat/completions`      | `Bearer`                     |

Requests that hit the wrong endpoint receive a `400 ProtocolMismatchError`
("Model 'MiniMax-M3' uses the X protocol. Use /v1/..."). Hit the row
that matches the provider and protocol surface you configured.

### Local Runtime Providers

Local OpenAI/Anthropic-compatible servers (Ollama, LM Studio, llama.cpp,
vLLM, LocalAI) are first-class provider instances. Each template uses
discovery-based verification: no hardcoded probe model. The connect flow
lets you choose a preset, assign a custom provider instance ID, and
optionally override the default base URL for LAN hosts.

Provider `base_url` values are operator-trusted outbound destinations. The
configuration validator checks URL syntax and embedded credentials, but does
not resolve or block private, loopback, or link-local hosts. Only point a
provider at a destination you intend EggPool to contact; use the local/LAN
examples here for explicitly trusted internal services.

```toml
# Example: LM Studio on a LAN host
[providers.lmstudio-office]
id = "lmstudio-office"
base_url = "http://192.168.1.42:1234/v1"
protocols = ["openai"]

[[providers.lmstudio-office.accounts]]
name = "default"
api_key_env = "LMSTUDIO_API_KEY"

[providers.lmstudio-office.auth]
mode = "none"

[providers.lmstudio-office.models_endpoint]
method = "GET"
path = "/models"
required = true

[providers.lmstudio-office.verify]
probe_protocol = "openai"
require_models = true
```

Local providers use `auth.mode = "none"` by default. The `custom-compatible`
template supports any OpenAI Chat Completions- or Anthropic
Messages-compatible endpoint with operator-configured base URL, protocols,
and auth.

### Static Model Seeds

When a provider's live model discovery is unavailable (e.g. the endpoint
does not expose a `/models` listing, or discovery is temporarily down),
static model seeds act as a fallback. Declare them under
`[[providers.<id>.static_models]]`. The international MiniMax template
ships without static seeds because live discovery is the source of
truth; providers like `minimax-cn` that need to pin a specific protocol
(where the family mapping would otherwise clear it) ship seeds as part
of the bundled template:

```toml
[[providers.minimax-cn.static_models]]
id = "MiniMax-M3"
display_name = "MiniMax-M3"
protocol = "openai"
supports_tools = true
supports_vision = false
```

Always mirror the live `id` / `display_name` exactly when adding fallback
seeds so the cache stays consistent with dynamic loading (for example,
`id = "MiniMax-M2.7-highspeed"` ships from the live endpoint as
`display_name = "MiniMax-M2.7-Highspeed"`).

Static rows participate in the same protocol, limit, and exposure
machinery as live-discovered entries. When the provider's
`models_endpoint.method = "DISABLED"` (or when live refresh returns no
rows), static entries still populate the catalog so routes can dispatch.
Live refreshes may augment static rows but must not erase explicit
static `protocol`, `supports_tools`, or `supports_vision` fields.

## Routing Priority and Model Collapse

When several providers can serve the same base model, EggPool exposes two
configuration knobs that decide *which* provider gets a given request and *how*
the model appears in `/v1/models`:

- **`routing_priority`**: per-provider integer (default `0`, must be `>= 0`).
  Higher values are preferred. Accounts inside the same priority tier are still
  load-balanced by the existing `QuotaFairScorer`.
- **`collapse_models`**: top-level `[models]` flag (default `false`). When
  `false`, the catalog exposes one provider-suffixed entry per
  `(model_id, provider_id)` (e.g. `minimax-m2.7/minimax`,
  `minimax-m2.7/openrouter`, `minimax-m2.7/opencode-go`). When `true`, the same
  base model collapses to a single unsuffixed `minimax-m2.7` ID.

The two knobs are independent. `collapse_models` changes the *catalog shape*;
`routing_priority` changes the *selection order* inside that shape.

### Account weight

Each `[[providers.<id>.accounts]]` entry may set a positive `weight` (default
`1.0`). Weight is a relative capacity/share hint used only after an account is
eligible and inside its priority tier:

- `weight = 1.0` is the baseline share.
- `weight = 2.0` gives an otherwise comparable account approximately twice the
  effective request/token capacity of `weight = 1.0`.
- `weight = 0.5` gives approximately half the effective capacity.

The scorer applies the multiplier to both request-count and token-count quota
pressure, including persisted load, reservations, offsets, and the projected
incoming request. It does not use cost. Higher `routing_priority` tiers still
win before weight is considered; health, circuit, quarantine, catalog, and
protocol eligibility gates also remain authoritative. Weight does not promise
an exact long-run request ratio when request sizes or provider health/capacity
histories differ substantially.

For example, two otherwise equivalent keys can receive a 2:1 relative share
hint like this:

```toml
[[providers.opencode-go.accounts]]
name = "primary"
api_key_env = "OPENCODE_GO_KEY_PRIMARY"
weight = 2.0

[[providers.opencode-go.accounts]]
name = "secondary"
api_key_env = "OPENCODE_GO_KEY_SECONDARY"
weight = 1.0
```

### Worked example

Three providers all expose `minimax-m2.7`. The desired order is
`minimax` first, `openrouter` second, `opencode-go` last, with three
`opencode-go` API keys load-balancing within their tier:

```toml
[models]
# collapse_models = false  # default; emit one suffixed entry per provider

[providers.opencode-go]
routing_priority = 0  # 3 API keys load balance within this tier

[providers.openrouter]
routing_priority = 2  # tried after minimax, before opencode-go

[providers.minimax]
routing_priority = 3  # tried first
```

With `collapse_models = false` and the priorities above, the catalog exposes
three provider-suffixed ids: `minimax-m2.7/minimax`, `minimax-m2.7/openrouter`,
and `minimax-m2.7/opencode-go`. Each is a standard `/v1/models` object with
only `id`, `object`, `owned_by`, and `name`; the priority order is a routing
fact, not a discovery field.

A request for `minimax-m2.7/minimax` first hits the `minimax`
accounts (load balanced by `QuotaFairScorer` inside the tier). If every
`minimax` account is unhealthy, exhausted, or fails pre-body, the
coordinator retries against `openrouter` accounts, then `opencode-go` accounts.

A request for `minimax-m2.7/opencode-go` only ever routes against
`opencode-go` accounts, regardless of priority. Priority only orders the
account set inside a single suffixed (or unsuffixed) model ID.

When `collapse_models = true`, the same three providers collapse to a single
`minimax-m2.7` entry. The router still picks one provider per request, with
the same priority ordering. The priority ordering remains a routing decision;
`/v1/models` entries stay standard four-field model objects with no priority
extension field.

### Defaults and migration

The defaults are `collapse_models = false` and `routing_priority = 0`. Existing
deployments that used the unsuffixed `minimax-m2.7` ID should either:

- Set `collapse_models = true` to keep the old single-ID exposure, or
- Rewrite the client to use the suffixed `minimax-m2.7/<provider>` IDs.

Either change is live-reloadable: provider blocks are `Live` under
`config_reload_policy.rs`, so run `eggpool rehash` to apply them without a
restart (see `docs/live-config-rehash.md`).

### Rebalancing providers

`eggpool connect` writes `routing_priority = 0` on every newly created provider
block. The value is left untouched on existing blocks, so adding more accounts
to an already-configured provider does not disturb the operator's tier choice.
Operators can rebalance later by editing a single number in
`[providers.<id>].routing_priority` and running `eggpool rehash` (provider
blocks are live-reloadable).

## Verification

Verify a provider's auth, model listing, and chat endpoints:

```bash
# Set API keys
set -a; source .env; set +a

# Verify config is valid
eggpool --config config.toml check-config

# Refresh provider models and inspect account health
eggpool --config config.toml models refresh
eggpool --config config.toml accounts status
```

## Provider-Specific Notes

### Groq

- Mostly OpenAI Chat Completions-compatible, but some OpenAI parameters are unsupported (e.g., `logprobs`, `logit_bias`, `n != 1`).
- 400s from unsupported optional fields are non-retryable user errors, not transient failures.
- Model IDs may use `org/model` format (e.g., `openai/gpt-oss-20b`).

### DeepInfra

- Model IDs use `org/model` format (e.g., `deepseek-ai/DeepSeek-V3`).
- Pass unknown JSON fields through unchanged; do not add provider-specific fields by default.

### Google Gemini

- Base URL includes `/v1beta/openai`; path composition must produce `.../openai/chat/completions`.
- Do not add Google-specific `extra_body.google.thinking_config` defaults.
- Model names change frequently; verify with live API key.

### Google Gemini (native)

- `gemini-native` uses the documented `x-goog-api-key` header and native
  `generateContent`/Interactions request and response grammars.
- Streaming `generateContent` requires the `alt=sse` query parameter.
- Native Interactions requests are stateless (`store = false`); model access
  and current model IDs must be verified with a live key.

### xAI

- Also documents Responses API and compaction endpoints; EggPool only uses its chat completions surface for xAI.
- Use a chat-compatible probe model for verification.

### Mistral

- Exposes native parameters (`safe_prompt`, `prompt_mode`, `random_seed`); EggPool passes request bodies through.
- Usage may be `{}` in responses; verifier should not require token counts.

### SiliconFlow

- Model IDs often include provider prefixes and slashes (e.g., `Pro/zai-org/GLM-4.7`).
- Ensure provider-suffixed exposure does not produce ambiguous IDs.

### DeepSeek

- The bundled profile exposes OpenAI Chat Completions at
  `https://api.deepseek.com/chat/completions` and Anthropic Messages at
  `https://api.deepseek.com/anthropic/v1/messages` under the same provider id.
- Both surfaces use `Authorization: Bearer`; DeepSeek's Messages API accepts
  Bearer auth and does not require a static `anthropic-version` header.
- Model discovery remains `GET https://api.deepseek.com/models`.

### Meta Model API

- The bundled `meta` profile uses `https://api.meta.ai/v1` with Chat Completions
  at `/chat/completions`, Responses at `/responses`, and Messages at `/messages`.
- All three surfaces use `Authorization: Bearer`.
- Model discovery uses `GET https://api.meta.ai/v1/models` and is not required
  (`require_models = false`).

### Moonshot AI

- The bundled `moonshot` profile uses the origin `https://api.moonshot.ai`;
  Chat Completions is `/v1/chat/completions`, Responses is `/v1/responses`, and
  Anthropic Messages is `/anthropic/v1/messages`.
- All three surfaces use `Authorization: Bearer`.
- Model discovery uses `GET https://api.moonshot.ai/v1/models` and is not
  required (`require_models = false`).

### Z.ai

- The bundled `zai` profile uses the origin `https://api.z.ai`; the general API
  surfaces are Chat Completions `/api/paas/v4/chat/completions`, Responses
  `/api/v1/responses`, and Anthropic Messages `/api/anthropic/v1/messages`.
- All three surfaces use `Authorization: Bearer`.
- The GLM Coding Plan `/api/coding/paas/v4` base is a separate plan and key
  variant and is not this default entry.
- The reviewed first-party documentation did not publish a model-listing
  endpoint, so discovery is not required (`require_models = false`).

### Anthropic Direct

- Model listing may not map cleanly to OpenAI `/models`. Start with `require_models = false`.
- Uses `x-api-key` header for auth, not `Authorization: Bearer`.

## Troubleshooting

### MiniMax 401 on a protocol surface

A 401 from MiniMax usually means the request used the wrong auth shape for its
protocol surface. The OpenAI surfaces
(`https://api.minimax.io/v1/chat/completions` and
`https://api.minimax.io/v1/responses`) use `Authorization: Bearer`; the
Anthropic Messages surface
(`https://api.minimax.io/anthropic/v1/messages`) uses `x-api-key` plus
`anthropic-version: 2023-06-01`. Use the bundled `minimax` profile with
`base_url = "https://api.minimax.io"`, `protocols = ["openai", "anthropic"]`,
and the explicit `wire_surfaces` shown above rather than overriding `base_url`
to the `/anthropic` subpath. Live model discovery is `GET /v1/models` under the
origin base; static model seeds are only a fallback if live discovery is
unavailable.

## OAuth / Consumer Subscription Exclusion

This provider catalog intentionally excludes:

- OAuth-only integrations (ChatGPT web, Claude Pro/Max web, Gemini consumer web)
- Browser login or device-code flows
- Cloud APIs requiring request signing (AWS Bedrock native, Azure OpenAI deployment-specific, Vertex AI native)
- Provider SDKs with hidden transport semantics

These require adapter support that EggPool does not currently implement.

## High-Concurrency HTTP Client Profiles

The ordinary connection limits are calibrated for low-power SBC/Raspberry Pi
deployments. Note the two pool scopes: `[upstream]` defaults to
`max_connections = 16`, while each `[providers.<id>]` block defaults to
`max_connections = 32` and `max_keepalive = 8` (`read_timeout_s = 300`,
`pool_timeout_s = 30`). The runtime
settings split into two independent axes that are easy to confuse:

| Setting | Scope | Effect |
|---------|-------|--------|
| `server.threads` | Compatibility/diagnostic value | Accepted within the validated range; does not select Tokio workers |
| `<provider>.max_connections` | Native connection pool per provider | Outbound HTTP connection parallelism |

Increasing `server.threads` does **not** raise provider connection limits,
and increasing `max_connections` does not change SQLite concurrency.
Each axis must be tuned for its bottleneck.

SQLite is not one of these axes. The runtime owns one read/write connection
behind one serialized gate, with one worker, and the console's runtime page
reports that as the "Stats DB" card.

### Low-power default

Suitable for Raspberry Pi 4 / 5 or any single-board computer. Matches
the shipped defaults and minimises RSS, file descriptors, and TLS
state:

```toml
[server]
threads = 1

[providers.opencode-go]
max_connections = 32
max_keepalive = 8
connect_timeout_s = 5
read_timeout_s = 300
write_timeout_s = 30
pool_timeout_s = 30
```

### High-concurrency coding-agent streaming

For OpenCode / Claude Code / Aider-style agents that keep many long
SSE streams open at once. Doubles the provider pool size, raises the
keepalive window so upstreams reuse TLS sessions, and lengthens the
read timeout to absorb slow model first-token latencies:

```toml
[server]
threads = 1

[providers.opencode-go]
max_connections = 256
max_keepalive = 128
connect_timeout_s = 5
read_timeout_s = 300
stream_timeouts = { first_byte_timeout_s = 900, idle_timeout_s = 900 }
write_timeout_s = 30
pool_timeout_s = 60
```

Keep `server.threads` at its compatibility default. Tokio's current-thread
runtime multiplexes dashboard work alongside active streams, but this key does
not raise provider-pool capacity. The real upstream-concurrency lever is
`max_connections`.

### Diagnostic low-noise mode

When reproducing an incident, drop the trace noise floor so the only
writes hitting SQLite are correctness-critical:

```toml
[routing.trace]
mode = "off"

[providers.opencode-go]
read_timeout_s = 300
stream_timeouts = { first_byte_timeout_s = 1800, idle_timeout_s = 1800 }
```

### Transport sizing guidance

- **Memory:** each `max_connections` slot keeps an open TLS state on
  warm idle. Going from 100 → 256 doubles the long-lived TLS object
  count. On a Raspberry Pi 4 with 4 GB RAM, do not exceed 200
  connections per provider.
- **File descriptors:** each connection holds one socket. Bump the
  process `nofile` ulimit to at least `2 × max_connections` plus headroom
   for SQLite, the Rust HTTP server, and DNS.
- **Provider throttling:** some upstreams rate-limit aggressively when
  they see bursty TLS handshakes. Raise `keepalive_timeout_s` to keep
  the pool warm rather than relying on short-lived connections.
- **Runtime ownership:** the native executable owns one lifecycle and generation
  model by design. Adding
  workers creates multiple EggPool processes that each open their own
  provider connection pool, which multiplies the connection budget and can push you
  past upstream per-IP rate limits.
# Embeddings

EggPool supports a narrow finite OpenAI-compatible text embeddings contract.
Embedding eligibility is operator-owned and separate from chat capability.
Set both an exact `embedding_models` allowlist and a fixed absolute
`embeddings_path` on a provider. EggPool never guesses `/embeddings` from a
chat path and never infers embedding support from a model name or chat profile.

For a locally qualified Ollama OpenAI-compatible endpoint, configure the
provider route according to its actual base URL (Ollama commonly serves
`/v1/embeddings`) and list only model IDs that have passed an operator
qualification request. The model must also exist in EggPool's ordinary model
catalog. For example:

```toml
[providers.local-ollama]
id = "local-ollama"
base_url = "http://127.0.0.1:11434/v1"
protocols = ["openai"]
embeddings_path = "/embeddings"
embedding_models = ["nomic-embed-text:latest"]

[providers.local-ollama.auth]
mode = "none"

[[providers.local-ollama.accounts]]
name = "ollama-local"
```

The example intentionally has no upstream API key. Keep the allowlist and route
paired: both omitted disables embeddings; setting only one is a configuration
error. The supported downstream encoding is float JSON. Optional dimensions
are forwarded and enforced against every returned vector. Input and response
bounds and response validation are documented in the [API reference](api-reference.md).

Ollama 0.17.7 with `nomic-embed-text:latest` was used to qualify the initial
local wire shape (single/array text input, ordered finite vectors, usage). That
does not guarantee other Ollama versions, models, third-party OpenAI-compatible
servers, or dimensions behavior. Qualify the exact server/model pair before
adding it to the allowlist. EggPool does not download model weights.
