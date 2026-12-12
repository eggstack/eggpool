import re,sys
for path in ['/site/stats','/site/models/glm-5.3-flash']:
    html=open('/dev/stdin').read() if False else None
import urllib.request
for path in ['/site/stats','/site/models/glm-5.3-flash']:
    html=urllib.request.urlopen('http://127.0.0.1:11892'+path).read().decode()
    print('=== '+path+' len='+str(len(html)))
    for m in re.finditer(r'<(article|section|nav|h1|h2)([^>]*)>', html):
        print(m.group(0)[:120])
