-- Migration 0084: Add the first-token latency histogram to usage_rollups
--
-- The trailing thirty-day window publishes an estimated p50 and p99 time
-- to first token.  The aggregate store keeps a sum and a count rather
-- than a distribution, so it gains a fixed, code-owned histogram: eleven
-- buckets whose upper bounds are 0, 25, 50, 100, 250, 500, 1000, 2000, 5000, 10000 and
-- 10000 milliseconds, with the last bucket open-ended.
--
-- The counters are additive and merge with the rest of the row's counters
-- on conflict.  Existing rows begin with empty histograms, because a
-- distribution that was never stored cannot be reconstructed.

ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_0 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_1 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_2 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_3 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_4 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_5 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_6 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_7 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_8 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_9 INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usage_rollups ADD COLUMN first_byte_ms_bucket_10 INTEGER NOT NULL DEFAULT 0;
