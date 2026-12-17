#!/usr/bin/env python3
"""Seed the verification harness with synthetic traffic (scratch only)."""
import random, sqlite3, datetime, sys

DB = sys.argv[1]
random.seed(20261210)

conn = sqlite3.connect(DB)
cur = conn.cursor()

MODELS = [
    ("glm-5.3-flash", 26, 620, 320),
    ("kimi-k3", 18, 480, 260),
    ("deepseek-v4.1", 12, 400, 210),
    ("minimax-m3.1-flash", 7, 300, 180),
]
COUNTRIES = [("US", 34), ("GB", 14), ("DE", 12), ("CN", 11), ("JP", 9), ("FR", 7), ("IN", 8), ("BR", 5)]
MEMBERS = [f"member-{i:02d}" for i in range(1, 15)]
BOUNDS = [0, 25, 50, 100, 250, 500, 1000, 2000, 5000, 10000, float("inf")]

now = datetime.datetime.now().replace(minute=0, second=0, microsecond=0)
rows = []
rollup = {}

for hour in range(30 * 24):
    ts = now - datetime.timedelta(hours=hour)
    diurnal = 1.0 + 0.45 * ((ts.hour - 9) % 24) / 12.0
    for model_id, base_n, ttft_hi, out_hi in MODELS:
        count = max(1, int(base_n * diurnal * random.uniform(0.55, 1.45)))
        for _ in range(count):
            error = random.random() < 0.035
            ttft = random.randint(40, ttft_hi)
            lat = ttft + random.randint(60, 900)
            inp = random.randint(400, 4200)
            out = random.randint(40, out_hi)
            country = random.choices([c for c, _ in COUNTRIES], weights=[w for _, w in COUNTRIES])[0]
            user = random.choice(MEMBERS) if random.random() < 0.78 else None
            key = (ts.date().isoformat(), model_id)
            agg = rollup.setdefault(key, [0, 0, 0, 0, 0, 0, 0, 0, 0, [0] * 11])
            agg[0] += 1
            if error:
                agg[1] += 1
            agg[2] += inp
            agg[3] += out
            agg[4] += lat
            agg[5] += random.randint(0, 500)
            agg[6] += random.randint(0, 120)
            agg[7] += ttft
            agg[8] += 1
            for index, bound in enumerate(BOUNDS):
                if ttft <= bound:
                    agg[9][index] += 1
                    break
            rows.append((1, model_id, ts.strftime("%Y-%m-%d %H:%M:%S"),
                         "error" if error else "completed", inp, out, float(lat),
                         "opencode-go", 1, ttft, country, user))

cur.executemany(
    "INSERT INTO requests(account_id, model_id, started_at, status, input_tokens, output_tokens,"
    " upstream_latency_ms, provider_id, streamed, first_byte_ms, client_country, user_id)"
    " VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
    rows,
)

BUCKET_COLUMNS = ",".join(f"first_byte_ms_bucket_{i}" for i in range(11))
for (day, model_id), agg in rollup.items():
    bucket = day + " 00:00:00"
    params = [bucket, model_id, agg[0], agg[1], agg[2], agg[3], agg[5], agg[6], agg[4], agg[7], agg[8]]
    params.extend(agg[9])
    sql = (
        "INSERT INTO usage_rollups(bucket_start, bucket_size_s, provider_id, model_id, account_id,"
        " protocol, streamed, status, request_count, error_count, input_tokens, output_tokens,"
        " cache_read_tokens, cache_write_tokens, latency_ms_sum, first_byte_ms_sum, first_byte_ms_count,"
        f" {BUCKET_COLUMNS})"
        " VALUES (?,'opencode-go',?,1,'openai',1,'completed',?,?,?,?,?,?,?,?,?,"
        + ",".join(["?"] * 11) + ")"
    )
    sql = sql.replace("VALUES (?,'opencode-go',?,1", "VALUES (?,86400,'opencode-go',?,1")
    cur.execute(sql, params)

cur.execute("UPDATE public_site_state SET stats_enabled = 1 WHERE singleton = 1")
conn.commit()
print("requests:", len(rows), "rollup rows:", len(rollup))
print("distinct members:", cur.execute("select count(distinct user_id) from requests").fetchone()[0])
print("stats_enabled:", cur.execute("select stats_enabled from public_site_state").fetchone()[0])
conn.close()
