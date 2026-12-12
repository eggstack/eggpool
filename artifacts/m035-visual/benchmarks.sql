-- Benchmark metadata for the M041 public benchmark panel.
-- Benchmarks live in the canonical model metadata; a stored override hides
-- one model's sources, which the panel states as its empty state.

INSERT OR REPLACE INTO model_info_canonical(model_id, status, summary, detail_json, first_seen_at, last_seen_at)
VALUES
  ('glm-5.3-flash', 'ready', 'GLM 5.3 Flash',
   '{"benchmarks":[{"name":"MMLU-Pro","score":71.4,"source":"OpenCompass","observed_at":"2026-11-02T00:00:00Z"},{"name":"SWE-bench Verified","score":48.2,"source":"SWE-bench","observed_at":"2026-11-05T00:00:00Z"}]}',
   datetime('now'), datetime('now')),
  ('kimi-k3', 'ready', 'Kimi K3',
   '{"benchmarks":[{"name":"MMLU-Pro","score":78.9,"source":"OpenCompass","observed_at":"2026-11-03T00:00:00Z"},{"name":"HumanEval","score":82.5,"source":"OpenAI","observed_at":"2026-11-06T00:00:00Z"}]}',
   datetime('now'), datetime('now')),
  ('deepseek-v4.1', 'ready', 'DeepSeek V4.1',
   '{"benchmarks":[{"name":"MMLU-Pro","score":76.1,"source":"OpenCompass","observed_at":"2026-11-04T00:00:00Z"}]}',
   datetime('now'), datetime('now'));

INSERT OR REPLACE INTO model_info_overrides(model_id, hide_benchmark_sources, created_at, updated_at)
VALUES ('deepseek-v4.1', 1, datetime('now'), datetime('now'));
