#!/usr/bin/env python3
"""Calibrate structural similarity for alignment (STYLE.md §5).

For each pair of consecutive code lines with the same indentation in the corpus, decide whether the
author aligned them, and compute how similar they are. Then show how well a threshold on the
similarity separates aligned from unaligned pairs.

Labels, from the first `=`, `:` or `=>` of each line (the anchor):
  aligned    both lines have the same anchor in the same column, and on one of them it is padded.
  unaligned  both lines have the same anchor in different columns, unpadded.
Other pairs are skipped: aligned or not, they look the same.

Usage: similarity.py [-v] FILE...
"""
import re
import sys
from collections import Counter

TOKEN = re.compile(r'''
    (?P<str>b?"(?:\\.|[^"\\])*"|b?'(?:\\.|[^'\\])'(?!\w))
  | (?P<life>'\w+)
  | (?P<num>\d[\w.]*)
  | (?P<id>[A-Za-z_]\w*)
  | (?P<p>::|=>|->|==|!=|<=|>=|&&|\|\||\+=|-=|\*=|/=|\.\.=?|[^\s\w])
''', re.X)

KEYWORDS = set('''as async await break const continue crate dyn else enum extern false fn for if impl in
let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use
where while'''.split())


def strip_comment(line):
    out, i, in_str = [], 0, False
    while i < len(line):
        c = line[i]
        if in_str:
            if c == '\\':
                out.append(line[i:i + 2]); i += 2; continue
            if c == '"':
                in_str = False
        elif c == '"':
            in_str = True
        elif line.startswith('//', i):
            break
        out.append(c); i += 1
    return ''.join(out).rstrip()


def tokens(code):
    """(text, kind, column) for each token; column counts tabs as 4."""
    res = []
    for m in TOKEN.finditer(code):
        kind = m.lastgroup
        text = m.group()
        if kind == 'id' and text in KEYWORDS:
            kind = 'kw'
        col = len(code[:m.start()].expandtabs(4))
        res.append((text, kind, col))
    return res


def abstract(tok):
    text, kind, _ = tok
    return {'id': 'I', 'str': 'L', 'num': 'L', 'life': 'T'}.get(kind, text)


def lcs(a, b):
    prev = [0] * (len(b) + 1)
    for x in a:
        cur = [0]
        for j, y in enumerate(b):
            cur.append(prev[j] + 1 if x == y else max(prev[j + 1], cur[j]))
        prev = cur
    return prev[-1]


def ratio(a, b):
    return 2 * lcs(a, b) / (len(a) + len(b)) if a and b else 0.0


PRIMARY = {'=', ':', '=>', '+=', '-='}


def first_anchor(code, toks):
    """The first `=`, `:` or `=>` of the line: (token, column, padded). Padded means the author
    added spaces before it: any space before `:`, 2+ before `=` or `=>`."""
    for text, _, col in toks:
        if text in PRIMARY:
            before = code.expandtabs(4)[:col]
            spaces = len(before) - len(before.rstrip(' '))
            padded = spaces >= 1 if text == ':' else spaces >= 2
            return text, col, padded
    return None


def label(code_a, code_b, ta, tb):
    a, b = first_anchor(code_a, ta), first_anchor(code_b, tb)
    if not a or not b or a[0] != b[0]:
        return None
    if a[1] == b[1]:
        return 'aligned' if a[2] or b[2] else None
    if not a[2] and not b[2]:
        return 'unaligned'
    return None


def pairs(path):
    lines = open(path, errors='replace').read().split('\n')
    prev = None
    for line in lines:
        code = strip_comment(line)
        if not code.strip() or code.strip().startswith(('#', '//')):
            prev = None
            continue
        indent = len(code) - len(code.lstrip('\t'))
        cur = (indent, code, tokens(code))
        if prev and prev[0] == indent:
            yield prev, cur
        prev = cur


def main():
    verbose = '-v' in sys.argv
    files = [f for f in sys.argv[1:] if f != '-v' and '.bak' not in f]
    rows = []
    for f in files:
        for (_, ca, ta), (_, cb, tb) in pairs(f):
            lab = label(ca, cb, ta, tb)
            if lab is None or len(ta) < 3 or len(tb) < 3:
                continue
            exact = ratio([t[0] for t in ta], [t[0] for t in tb])
            struct = ratio([abstract(t) for t in ta], [abstract(t) for t in tb])
            rows.append((lab, exact, struct, ca.strip(), cb.strip()))

    count = Counter(r[0] for r in rows)
    print(f"pairs: aligned {count['aligned']}, unaligned {count['unaligned']}\n")
    for name, idx in (('exact tokens', 1), ('structure (identifiers and literals abstracted)', 2)):
        print(f"== {name}: share of the pairs at or above the threshold")
        print("  threshold  aligned  unaligned  accuracy")
        best = None
        for t in [x / 20 for x in range(4, 20)]:
            a = sum(1 for r in rows if r[0] == 'aligned' and r[idx] >= t) / max(count['aligned'], 1)
            u = sum(1 for r in rows if r[0] == 'unaligned' and r[idx] >= t) / max(count['unaligned'], 1)
            acc = sum(1 for r in rows if (r[idx] >= t) == (r[0] == 'aligned')) / len(rows)
            best = max(best or (0, 0), (acc, t))
            print(f"  {t:9.2f}  {a:7.0%}  {u:9.0%}  {acc:8.0%}")
        print(f"  best: {best[1]:.2f} ({best[0]:.0%} of pairs labelled correctly)\n")
        if verbose:
            t = best[1]
            for lab, want in (('aligned', False), ('unaligned', True)):
                bad = [r for r in rows if r[0] == lab and (r[idx] >= t) == want]
                print(f"  {lab} pairs on the wrong side of {t:.2f} ({len(bad)}), sample:")
                for r in bad[:: max(len(bad) // 8, 1)][:8]:
                    print(f"    {r[idx]:.2f}  {r[3][:70]}\n          {r[4][:70]}")
            print()


if __name__ == '__main__':
    main()
