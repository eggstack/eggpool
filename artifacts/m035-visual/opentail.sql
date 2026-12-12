-- Add thirty slow observations to the newest month bucket so the
-- trailing thirty-day window's p99 rank falls inside the histogram's
-- open-ended band, which has no upper bound. The p50 rank stays in the
-- bounded band, so the page publishes one bounded estimate and one figure
-- that must be marked as a lower bound.
UPDATE usage_rollups
SET first_byte_ms_bucket_10 = 30,
    first_byte_ms_count = first_byte_ms_count + 30,
    first_byte_ms_sum = first_byte_ms_sum + 360000,
    request_count = request_count + 30,
    input_tokens = input_tokens + 30000,
    output_tokens = output_tokens + 15000,
    latency_ms_sum = latency_ms_sum + 360000
WHERE first_byte_ms_bucket_10 = 0
  AND rowid = (
    SELECT rowid FROM usage_rollups
    WHERE bucket_start = (SELECT MAX(bucket_start) FROM usage_rollups)
      AND model_id = 'glm-5.3-flash'
    LIMIT 1
);

SELECT 'observations',
       SUM(first_byte_ms_bucket_0) + SUM(first_byte_ms_bucket_1) + SUM(first_byte_ms_bucket_2)
       + SUM(first_byte_ms_bucket_3) + SUM(first_byte_ms_bucket_4) + SUM(first_byte_ms_bucket_5)
       + SUM(first_byte_ms_bucket_6) + SUM(first_byte_ms_bucket_7) + SUM(first_byte_ms_bucket_8)
       + SUM(first_byte_ms_bucket_9) + SUM(first_byte_ms_bucket_10) AS total,
       SUM(first_byte_ms_bucket_10) AS open_band
FROM usage_rollups
WHERE bucket_start >= datetime('now', '-30 days');
