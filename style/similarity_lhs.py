"""Alignment calibration: the left side of the first `=`, `:` or `=>`. Usage: similarity_lhs.py FILE..."""
import sys, importlib.util, collections
spec = importlib.util.spec_from_file_location('sim', __import__('os').path.join(__import__('os').path.dirname(__file__), 'similarity.py'))
sim = importlib.util.module_from_spec(spec); spec.loader.exec_module(sim)
rows=[]
for f in sys.argv[1:]:
    if '.bak' in f: continue
    for (_, ca, ta), (_, cb, tb) in sim.pairs(f):
        lab = sim.label(ca, cb, ta, tb)
        if not lab: continue
        a, b = sim.first_anchor(ca, ta), sim.first_anchor(cb, tb)
        la = [t for t in ta if t[2] < a[1]]; lb = [t for t in tb if t[2] < b[1]]
        wa = len(''.join(t[0] for t in la)); wb = len(''.join(t[0] for t in lb))
        same_first = la[:1] and lb[:1] and la[0][0] == lb[0][0]
        lhs_struct = sim.ratio([sim.abstract(t) for t in la], [sim.abstract(t) for t in lb])
        rows.append((lab, a[0], abs(wa - wb), same_first, lhs_struct, ca.strip(), cb.strip()))
c = collections.Counter((r[0], r[1]) for r in rows)
print("by anchor:", sorted(c.items()))
print("\nfirst token of the left side equal:")
for lab in ('aligned', 'unaligned'):
    rs = [r for r in rows if r[0] == lab]
    print(f"  {lab:9}  same {sum(1 for r in rs if r[3]):4}  different {sum(1 for r in rs if not r[3]):4}")
print("\nleft side width difference (chars):")
for lo, hi in ((0, 4), (5, 9), (10, 14), (15, 19), (20, 999)):
    a = sum(1 for r in rows if r[0] == 'aligned' and lo <= r[2] <= hi)
    u = sum(1 for r in rows if r[0] == 'unaligned' and lo <= r[2] <= hi)
    print(f"  {lo:3}-{hi:<3}  aligned {a:4}  unaligned {u:4}")
print("\nunaligned pairs with the same first token and width difference < 20:")
for r in [r for r in rows if r[0] == 'unaligned' and r[3] and r[2] < 20][:40]:
    print(f"  d={r[2]:2}  {r[5][:60]}\n        {r[6][:60]}")
