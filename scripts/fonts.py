import re, base64, io, sys, os
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from fontTools import subset

css_path, out_dir = sys.argv[1], sys.argv[2]
os.makedirs(out_dir, exist_ok=True)
css = open(css_path, encoding='utf-8').read()
faces = re.findall(r'@font-face\s*\{(.*?)\}', css, re.S)
fonts = {}
for f in faces:
    fam = re.search(r'font-family:\s*"([^"]+)"', f).group(1)
    style = (re.search(r'font-style:\s*(\w+)', f) or [None, 'normal'])[1]
    data = re.search(r'base64,([A-Za-z0-9+/=]+)', f).group(1)
    fonts[(fam, style)] = base64.b64decode(data)
    print("found", fam, style, len(fonts[(fam, style)]))

UNICODES = list(range(0x20, 0x7F)) + list(range(0xA0, 0x180)) + list(range(0x180, 0x250)) + \
    list(range(0x2000, 0x2070)) + list(range(0x20A0, 0x20C1)) + list(range(0x2100, 0x2200)) + \
    list(range(0x2190, 0x2200)) + list(range(0x2200, 0x2300)) + list(range(0x2500, 0x2600)) + \
    list(range(0x25A0, 0x2600)) + list(range(0x0370, 0x0400)) + list(range(0x0400, 0x0530))

def make(fam, style, axes, out_name):
    tt = TTFont(io.BytesIO(fonts[(fam, style)]))
    tt.flavor = None
    if 'fvar' in tt:
        avail = {a.axisTag: (a.minValue, a.defaultValue, a.maxValue) for a in tt['fvar'].axes}
        loc = {}
        for tag, (lo, df, hi) in avail.items():
            v = axes.get(tag, df)
            loc[tag] = max(lo, min(hi, v))
        tt = instancer.instantiateVariableFont(tt, loc, updateFontNames=False)
    opts = subset.Options()
    opts.layout_features = ['kern', 'liga', 'calt', 'tnum', 'lnum', 'case', 'ss01', 'locl', 'mark', 'mkmk', 'ccmp']
    opts.name_IDs = ['*']
    opts.hinting = False
    opts.notdef_outline = True
    opts.glyph_names = False
    s = subset.Subsetter(opts)
    s.populate(unicodes=UNICODES)
    s.subset(tt)
    path = os.path.join(out_dir, out_name)
    tt.save(path)
    print("wrote", out_name, os.path.getsize(path), "axes", {a: axes.get(a) for a in axes})

make("Instrument Sans", "normal", {"wght": 400, "wdth": 100}, "InstrumentSans-Regular.ttf")
make("Instrument Sans", "normal", {"wght": 560, "wdth": 100}, "InstrumentSans-Medium.ttf")
make("Instrument Sans", "normal", {"wght": 640, "wdth": 100}, "InstrumentSans-SemiBold.ttf")
make("Bricolage Grotesque", "normal", {"wght": 620, "opsz": 32, "wdth": 100}, "BricolageGrotesque-SemiBold.ttf")
make("Geist Mono", "normal", {"wght": 420}, "GeistMono-Regular.ttf")
make("Instrument Serif", "italic", {}, "InstrumentSerif-Italic.ttf")
