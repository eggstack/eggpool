
import json, collections
rows = [json.loads(l) for l in open("artifacts/site-review/results.jsonl")]
nav = lambda s: s.get("cls","") in ("site-nav","site-ticker") or s.get("tag")=="nav"
print("page,width,overflow,scrollables(non-nav),smallTargets")
for r in rows:
    sc = [s for s in r.get("scrollables",[]) if not nav(s)]
    print(f"{r['page']},{r['width']},{r['overflow']},{len(sc)},{r.get('smallTargets')}")
    if sc:
        print("   scroll:", [(s['cls'] or s['tag'], s['cw'], s['sw']) for s in sc][:4])
worst = collections.Counter()
for r in rows:
    if r["width"] <= 390:
        for s in r.get("scrollables",[]):
            if not nav(s):
                worst[(r['page'], s['cls'] or s['tag'])] = (s['cw'], s['sw'])
print("\nmobile scroll containers:", dict(list(worst.items())[:20]))
