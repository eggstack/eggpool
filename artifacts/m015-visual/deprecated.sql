INSERT OR IGNORE INTO models(model_id, display_name, provider_id) VALUES ('__deprecated__','Deprecated models','m015live-sentinel-provider');
INSERT INTO requests(account_id, model_id, started_at, completed_at, status, input_tokens, output_tokens, cost_microdollars, upstream_latency_ms, streamed, first_byte_ms, provider_id, error_message, upstream_request_id, proxy_request_id)
VALUES (1,'__deprecated__', datetime('now','-30 minutes'), datetime('now','-30 minutes'), 'completed', 4000, 2000, 987654321, 120, 1, 60, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-dep');
