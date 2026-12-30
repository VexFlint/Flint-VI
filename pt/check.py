"""Does the path tracing still hold in this version of VODKA (and of the game)?

  python -I pt/check.py                 the code: hooks, sizes, conflicts
  python -I pt/check.py <game.err>      also what the game really did at its last start

VODKA_SHADERS: the "shader-replace" folder of a VODKA release, to compare ours with its own.
"""
import os, pathlib, re, subprocess, sys
sys.stdout.reconfigure(encoding='utf-8')
ROOT = pathlib.Path(__file__).resolve().parent.parent
GPU = ROOT / 'crates/larp-gpu/src'
bad = 0
def say(ok, what, more=''):
    global bad
    bad += not ok
    print(('ok      ' if ok else 'PROBLEM '), what, more)

# 1. The places of VODKA's code that call ours: (file, text, how many).
HOOKS = [
    ('lib.rs', 'mod full_pt;', 1),
    ('draw.rs', 'crate::full_pt::note_scene(', 1), ('draw.rs', 'crate::full_pt::swap_scene(', 1),
    ('draw.rs', 'crate::full_pt::before(', 2), ('draw.rs', 'crate::full_pt::after(', 2),
    ('draw.rs', 'crate::full_pt::skips(', 2), ('draw.rs', 'crate::full_pt::note_arguments(', 1),
    ('pipeline/host.rs', 'crate::full_pt::takes_world(', 1), ('pipeline/host.rs', 'ShaderRegister: 247', 1),
    ('rr.rs', 'crate::full_pt::wants_rr()', 1), ('rr.rs', 'crate::full_pt::rr_model()', 1),
    ('rr/motion.rs', 'crate::full_pt::mirrored()', 1),
]
for f, text, n in HOOKS:
    p = GPU / f
    got = p.read_text(encoding='utf-8').count(text) if p.exists() else -1
    say(got == n, f'hook {f}: {text}', '' if got == n else f'(found {got}, expected {n})')
n = (GPU / 'rr/convert.rs').read_text(encoding='utf-8').count('full_pt')
say(n >= 1, 'hook rr/convert.rs', f'({n} calls)')

# 2. Nothing left of a merge.
left = [str(p.relative_to(ROOT)) for d in ('crates/larp-gpu/src', 'apps/larp') for p in (ROOT / d).rglob('*')
        if p.suffix in ('.rs', '.hlsl', '.hlsli', '.toml') and re.search(r'^(<{7} |>{7} )', p.read_text(encoding='utf-8', errors='replace'), re.M)]
say(not left, 'no merge conflict left', ' '.join(left))

# 3. The shaders are there and newer than nothing: every one the program asks for.
rs = (GPU / 'full_pt.rs').read_text(encoding='utf-8')
asked = set(re.findall(r'include_bytes!\("full_pt/(\w+)\.dxil"\)', rs))
gone = sorted(a for a in asked if not (GPU / f'full_pt/{a}.dxil').exists())
say(not gone, f'{len(asked)} shaders compiled', ' '.join(gone))

# 3b. The buffer the program makes is as long as the shaders think, in both builds.
def last(big):
    kept, out = [], []
    for line in (GPU / 'full_pt/shared.hlsli').read_text(encoding='utf-8').splitlines():
        m = re.match(r'\s*#\s*(ifdef|ifndef|else|endif)\b\s*(\w*)', line)
        if m and m[1] == 'ifdef': kept.append(big if m[2] == 'BIG' else False)
        elif m and m[1] == 'ifndef': kept.append(not big if m[2] == 'BIG' else True)
        elif m and m[1] == 'else': kept[-1] = not kept[-1]
        elif m and m[1] == 'endif': kept.pop()
        elif all(kept):
            d = re.match(r'\s*#define\s+(\w+)\s+(.+?)\s*(//.*)?$', line)
            if d and '"' not in d[2]: out.append((d[1], re.sub(r'\b(\d+)u\b', r'\1', d[2])))
    known = dict(out)
    def value(name, deep=0):
        text = re.sub(r'\b[A-Z_][A-Z_0-9]*\b', lambda m: str(value(m[0], deep + 1)) if m[0] in known and deep < 40 else m[0], known[name])
        return int(eval(text.replace('/', '//'), {'__builtins__': {}}))
    return value('OFF_END')
def made(big):
    known = {}
    for name, text in re.findall(r'^(?:pub\(crate\) )?const (PIXELS|CELLS|CELLS_LIT|SMALL|RAYS|HINTS|WATERS_SIZE|KNOWN|RISES_SIZE|WORLD): u64 = (.+?);$', rs, re.M):
        text = re.sub(r'if BIG \{ (.+?) \} else \{ (.+?) \}', r'\1' if big else r'\2', text)
        known[name] = int(eval(text.replace('/', '//'), {'__builtins__': {}}, dict(known)))
    return known['WORLD']
for big in (False, True):
    a, b = made(big), last(big)
    say(a >= b, f"size of the buffer {'(big version) ' if big else ''}{a / 2**20:.1f} MB", f'(the shaders go up to {b / 2**20:.1f} MB)')

# 3d. No place of the shared buffer is kept by two passes that mean different things:
# the count of lamps once shared the place of the paints, and cars changed colour.
MEANT = {  # address: the files that do write the same thing there, or one clears it for the other
    **{a: {'gather', 'trace'} for a in (24, *range(112, 128, 4))}, **{a: {'gather', 'scene'} for a in range(32, 48, 4)},
    **{a: {'gather', 'lamps'} for a in range(64, 80, 4)}, 384: {'glass', 'path', 'stages'}, 388: {'path', 'stages'},
    704: {'path', 'trace'}, 708: {'path', 'trace'}, 984: {'lamps', 'trace'}, 988: {'lamps', 'trace'},
    **{a: {'night', 'sun', 'gather'} for a in range(800, 872, 4)},
    9612: {'gather', 'instead'}, 9616: {'path', 'stages'}, **{a: {'instead', 'trace'} for a in range(9656, 9676, 4)},
    **{a: {'gather', 'instead'} for a in range(9732, 9744, 4)}, 9756: {'gather', 'matter'}, 9760: {'gather', 'matter'},
    9776: {'gather', 'matter'}, 9852: {'gather', 'stages'},
}
src = {p.stem: re.sub(r'//[^\n]*', '', p.read_text(encoding='utf-8')) for p in (GPU / 'full_pt').glob('*.hlsl*')}
places = {m[1]: m[2].strip() for s in src.values() for m in re.finditer(r'#define (OFF_\w+) +([^\n]+)', s)}
def fixed(text, deep=0):
    text = re.sub(r'\bOFF_\w+', lambda m: '(' + places.get(m[0], '?') + ')', text)
    if 'OFF_' in text: return fixed(text, deep + 1) if deep < 9 else None
    text = re.sub(r'(\d)u\b', r'\1', text)
    return int(eval(text, {'__builtins__': {}})) if re.fullmatch(r'[\d\s+*()]+', text) else None
written = {}
for name, s in src.items():
    for kind, text in re.findall(r'world\.(Store[234]?|Interlocked\w+)\(([^,]+),', s):
        at = fixed(text)
        for k in range({'Store2': 2, 'Store3': 3, 'Store4': 4}.get(kind, 1) if at is not None else 0):
            written.setdefault(at + 4 * k, set()).add(name)
twice = [f'{a} ({", ".join(sorted(w))})' for a, w in sorted(written.items()) if len(w) > 1 and not w <= MEANT.get(a, set())]
say(not twice, f'{len(written)} places in memory, none shared by mistake', ' '.join(twice))

# 3c. What ours of a pass take that VODKA has its own version of is there in that version.
DXC = sorted(pathlib.Path('C:/Program Files (x86)/Windows Kits/10/bin').glob('*/x64/dxc.exe'))
OWN = pathlib.Path(os.environ.get('VODKA_SHADERS') or ROOT / 'target/shader-replace')  # the folder that comes with VODKA; skipped without it
hashes = {n: h for n, h in re.findall(r'^const ([A-Z_]+): &str = "([0-9a-f]{16})";', rs, re.M)}
def binds(p):
    text = subprocess.run([str(DXC[-1]), '-dumpbin', str(p)], capture_output=True, text=True, errors='replace').stdout
    found = re.findall(r'^;.*\s(?:CB|T|U|S)\d+\s+(cb|t|u|s)(\d+)(?:,space(\d+))?\s+(\d+|unbounded)\s*$', text, re.M)
    return {(k, int(n), int(s or 0)) for k, n, s, _ in found if k != 's'}
if DXC and OWN.is_dir():
    tried = 0
    for pass_, jobs in re.findall(r'^\s+([A-Z_]+)(?: if [^\n]*?)? => (&\[.*?\]\)?,|Some\(.*?\),)$', rs, re.M | re.S):
        for name in re.findall(r'include_bytes!\("full_pt/(\w+)\.dxil"\)', jobs):
            theirs = OWN / f'{hashes.get(pass_, "")}.compute.dxil'
            if not theirs.exists() or name.endswith('Lists'): continue
            tried += 1
            lost = binds(GPU / f'full_pt/{name}.dxil') - binds(theirs) - {('u', 247, 1)}
            say(not lost, f'{name} on the pass {pass_}', ' '.join(f'{k}{n},space{s} missing' for k, n, s in sorted(lost)))
    say(tried > 0, f'{tried} shaders compared with VODKA\'s own versions')

# 4. Slot 247 of the root space is still free in VODKA's own code.
taken = [p.name for p in (ROOT / 'crates/larp-shader/src').rglob('*.rs') if re.search(r'root_uavs?[^\n]{0,60}\b247\b', p.read_text(encoding='utf-8', errors='replace'))]
say(not taken, 'slot u247 free', ' '.join(taken))

# 5. What the game did with it.
wanted = {h: n for n, h in re.findall(r'^const ([A-Z_]+): &str = "([0-9a-f]{16})";', rs, re.M)}
wanted = {h: n for h, n in wanted.items() if n != 'SUN_LAST'}
if len(sys.argv) > 1:
    log = re.sub(r'\x1b\[[0-9;]*m', '', pathlib.Path(sys.argv[1]).read_text(encoding='utf-8', errors='replace'))
    stages = {}
    for m in re.finditer(r'PT full: stage hash=(\w+) stage_fallback=(\w+) stage_lean=(\w+) replaced=\w+ dwords=(\d+) taken=(\w+)', log):
        stages.setdefault(m[1], []).append(m[2] == 'false' and m[3] == 'false' and int(m[4]) <= 62 and m[5] == 'false')
    for h, name in wanted.items():
        say(any(stages.get(h, [])), f'pass of the game {name} {h}', '' if h in stages else '(never seen: the game or VODKA changed this shader, or the scene did not need it)')
    print('pipelines of our own:', len(set(re.findall(r'PT full: pipeline ready name="(\w+)"', log))))
    wrong = [l[:260] for l in log.splitlines() if re.search(r'(ERROR|WARN).*(full_pt|PT full|device removed|DEVICE_REMOVED)|panicked', l)]
    say(not wrong, 'no error in the log', '\n  '.join([''] + wrong[:8]))
else:
    print(f'{len(wanted)} passes of the game followed; to check them, give the game.err of a start.')
print('\n' + ('All good.' if not bad else f'{bad} problem(s).'))
sys.exit(bool(bad))
