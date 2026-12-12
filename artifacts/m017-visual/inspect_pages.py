import re, sys, urllib.request
BASE = 'http://127.0.0.1:11887'
def get(path):
    with urllib.request.urlopen(BASE + path) as r:
        return r.read().decode('utf-8', 'replace')
home = get('/site')
nav = re.search(r'<nav class="site-nav">(.*?)</nav>', home, re.S)
print('NAV:', re.sub(r'\s+', ' ', nav.group(1)).strip()[:800] if nav else 'none')
cards = re.findall(r'href="([^"]+)"[^>]*>\s*<h3>([^<]+)</h3>', home)
print('CARDS:', cards)
for path in ['/site/quickstart', '/site/docs/quickstart', '/site/docs']:
    h = get(path)
    title = re.search(r'<title>(.*?)</title>', h, re.S)
    h1 = re.search(r'<h1>(.*?)</h1>', h, re.S)
    print(path, '->', 'title:', (title.group(1) if title else None), '| h1:', re.sub(r'\s+',' ', h1.group(1)) if h1 else None, '| bytes:', len(h))
    body = re.sub(r'<[^>]+>', ' ', h)
    body = re.sub(r'\s+', ' ', body)
    print('   text:', body[:260])