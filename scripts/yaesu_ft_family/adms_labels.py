# adms_labels.py DECOMP_DIR ORACLE_OUT — for every setData field ADMS saw change between
# base and ours_set, the label ADMS's own combo box shows at the stored index.
import sys, re, glob, os, html
d, out = sys.argv[1], sys.argv[2]
cs = open(glob.glob(os.path.join(d, '*', 'SetForm.cs'))[0], encoding='utf-8', errors='replace').read()
rx = open(glob.glob(os.path.join(d, '*SetForm.resx'))[0], encoding='utf-8', errors='replace').read()
items = {}
for m in re.finditer(r'<data name="(\w+)\.Items(\d*)" xml:space="preserve"><value>(.*?)</value>', rx, re.S):
    items.setdefault(m.group(1), {})[int(m.group(2) or 0)] = html.unescape(m.group(3))
link = {}
for m in re.finditer(r'(\w+)\.SelectedIndex = (?:\(int\))?\(?memWork\.setData\.(\w+)\)?\s*([-+]\s*\d+)?;', cs):
    link.setdefault(m.group(2), (m.group(1), int((m.group(3) or '0').replace(' ', ''))))
blocks = open(out).read().split('FILE ')[1:]
sets = lambda b: dict(l[4:].split('=', 1) for l in b.splitlines() if l.startswith('SET '))
base, s = sets(blocks[0]), sets(blocks[2])
for k in s:
    if s[k] == base.get(k): continue
    if k in link:
        cmb, off = link[k]; it = items.get(cmb, {})
        lab = lambda v: it.get(int(v) + off, '?') if v.strip().isdigit() else v
        print(f'{k:28} {cmb:34} {lab(base[k])!r:22} -> {lab(s[k])!r}')
    else:
        print(f'{k:28} (no combo)  {base[k][:30]!r} -> {s[k][:40]!r}')
