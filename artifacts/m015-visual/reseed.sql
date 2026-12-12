-- Re-seed the throwaway fixture so the catalog keeps these models as durable rows.
DELETE FROM requests;
DELETE FROM account_models WHERE model_id IN ('visual-alpha-1','visual-beta-2','visual-gamma-3');
DELETE FROM models WHERE model_id IN ('visual-alpha-1','visual-beta-2','visual-gamma-3');

INSERT INTO models(model_id, display_name, provider_id) VALUES
  ('visual-alpha-1', 'Visual Alpha 1', 'm015live-sentinel-provider'),
  ('visual-beta-2',  'Visual Beta 2',  'm015live-sentinel-provider');
INSERT INTO account_models(account_id, model_id, enabled) VALUES
  (1,'visual-alpha-1',1),
  (1,'visual-beta-2',1);

INSERT INTO requests(account_id, model_id, started_at, completed_at, status, input_tokens, output_tokens, cost_microdollars, upstream_latency_ms, streamed, first_byte_ms, provider_id, error_message, upstream_request_id, proxy_request_id)
VALUES
  (1,'visual-alpha-1', datetime('now','-3 hours'), datetime('now','-3 hours'), 'completed', 1200, 640, 0, 810, 1, 120, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-1'),
  (1,'visual-alpha-1', datetime('now','-2 hours'), datetime('now','-2 hours'), 'completed', 1100, 520, 0, 640, 1, 180, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-2'),
  (1,'visual-alpha-1', datetime('now','-90 minutes'), datetime('now','-90 minutes'), 'completed', 1500, 730, 0, 940, 1, 240, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-3'),
  (1,'visual-alpha-1', datetime('now','-60 minutes'), datetime('now','-60 minutes'), 'completed', 1000, 430, 0, 520, 1, 300, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-4'),
  (1,'visual-alpha-1', datetime('now','-30 minutes'), datetime('now','-30 minutes'), 'completed', 1300, 610, 0, 700, 1, 420, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-5'),
  (1,'visual-alpha-1', datetime('now','-20 minutes'), datetime('now','-20 minutes'), 'error', 0, 0, 987654321, 1500, 0, NULL, 'm015live-sentinel-provider', 'M015LIVE-SENTINEL-ERROR', 'M015LIVE-SENTINEL-UPSTREAM-REQ', 'm015live-proxy-6'),
  (1,'visual-beta-2', datetime('now','-45 minutes'), datetime('now','-45 minutes'), 'completed', 900, 380, 0, 480, 1, 260, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-7'),
  (1,'visual-beta-2', datetime('now','-10 minutes'), datetime('now','-10 minutes'), 'completed', 880, 360, 0, 460, 1, 640, 'm015live-sentinel-provider', NULL, NULL, 'm015live-proxy-8');
