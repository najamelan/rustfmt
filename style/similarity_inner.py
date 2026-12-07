"""Alignment calibration: columns inside the line (`,` and closing delimiters). Usage: similarity_inner.py FILE..."""
import sys, importlib.util, collections
spec = importlib.util.spec_from_file_location('sim', __import__('os').path.join(__import__('os').path.dirname(__file__), 'similarity.py'))
sim = importlib.util.module_from_spec(spec); spec.loader.exec_module(sim)

def match(a, b):
    """Index pairs of an LCS of the abstract token sequences."""
    n, m = len(a), len(b)
    T = [[0]*(m+1) for _ in range(n+1)]
    for i in range(n-1, -1, -1):
        for j in range(m-1, -1, -1):
            T[i][j] = T[i+1][j+1]+1 if a[i] == b[j] else max(T[i+1][j], T[i][j+1])
    i = j = 0; out = []
    while i < n and j < m:
        if a[i] == b[j]: out.append((i, j)); i += 1; j += 1
        elif T[i+1][j] >= T[i][j+1]: i += 1
        else: j += 1
    return out

INNER = {',', ')', ']', '}', '('}
rows = []
for f in sys.argv[1:]:
    if '.bak' in f: continue
    for (_, ca, ta), (_, cb, tb) in sim.pairs(f):
        if len(ta) < 4 or len(tb) < 4: continue
        aa = [sim.abstract(t) for t in ta]; ab = [sim.abstract(t) for t in tb]
        ea, eb = ca.expandtabs(4), cb.expandtabs(4)
        same = diff = 0; padded = False
        for i, j in match(aa, ab):
            if aa[i] not in INNER or i == len(ta)-1 or j == len(tb)-1 or i == 0: continue
            if ta[i][2] == tb[j][2]:
                same += 1
                for code, t in ((ea, ta[i]), (eb, tb[j])):
                    before = code[:t[2]]
                    sp = len(before) - len(before.rstrip(' '))
                    if (t[0] in ',)]}' and sp >= 1 and before.rstrip(' ')[-1:] not in '([{') or sp >= 2: padded = True
            else:
                diff += 1
        if padded and same:
            lab = 'aligned'
        elif not padded and diff and not same:
            lab = 'unaligned'
        else:
            continue
        rows.append((lab, sim.ratio(aa, ab), sim.ratio([t[0] for t in ta], [t[0] for t in tb]), ca.strip(), cb.strip()))

c = collections.Counter(r[0] for r in rows)
print(f"pairs: aligned {c['aligned']}, unaligned {c['unaligned']}")
for name, idx in (('structure', 1), ('exact', 2)):
    print(f"\n== {name}\n  threshold  aligned  unaligned  accuracy")
    for t in [x/20 for x in range(6, 20)]:
        a = sum(1 for r in rows if r[0]=='aligned' and r[idx]>=t)/c['aligned']
        u = sum(1 for r in rows if r[0]=='unaligned' and r[idx]>=t)/c['unaligned']
        acc = sum(1 for r in rows if (r[idx]>=t)==(r[0]=='aligned'))/len(rows)
        print(f"  {t:9.2f}  {a:7.0%}  {u:9.0%}  {acc:8.0%}")
print("\nunaligned with structure >= 0.8:")
for r in [r for r in rows if r[0]=='unaligned' and r[1] >= 0.8][:14]:
    print(f"  {r[1]:.2f}  {r[3][:66]}\n        {r[4][:66]}")
print("\naligned with structure < 0.7:")
for r in [r for r in rows if r[0]=='aligned' and r[1] < 0.7][:10]:
    print(f"  {r[1]:.2f}  {r[3][:66]}\n        {r[4][:66]}")
