-- Late fixture rows inserted after the stats cache was warm.
INSERT OR IGNORE INTO models(model_id, display_name, provider_id) VALUES
  ('visual-gamma-3', 'Visual Gamma 3', 'm015live-sentinel-provider');
INSERT INTO requests(account_id, model_id, started_at, completed_at, status, input_tokens, output_tokens, cost_microdollars, upstream_latency_ms, streamed, first_byte_ms, provider_id, error_message, upstream_request_id, proxy_request_id)
VALUES
  (1,'visual-gamma-3', datetime('now','-5 minutes'), datetime('now','-5 minutes'), 'completed', 700, 250, 0, 350, 1, 150, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-9');
