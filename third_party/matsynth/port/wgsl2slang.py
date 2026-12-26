"""Машинный перенос шейдеров Matsynth с WGSL на Slang, строка в строку.

Запуск: python3 -I wgsl2slang.py файл.wgsl > файл.slang (см. check.sh)."""
import re, sys

TYPES = [("vec4f","float4"),("vec3f","float3"),("vec2f","float2"),("vec4i","int4"),("vec3i","int3"),("vec2i","int2"),
         ("vec4u","uint4"),("vec3u","uint3"),("vec2u","uint2"),("f32","float"),("i32","int"),("u32","uint")]

NOINLINE = ["solid_noise", "solid_fbm", "solid_grains"]

def types(s):
    for a,b in TYPES:
        s = re.sub(r"\b%s\b" % a, b, s)
    return s

def split_args(s, start):
    """s[start] == '(' ; return (list of args, index after ')')."""
    depth=0; args=[]; cur=start+1; i=start
    while True:
        c=s[i]
        if c in "([": depth+=1
        elif c in ")]":
            depth-=1
            if depth==0:
                args.append(s[cur:i]); return args, i+1
        elif c=="," and depth==1:
            args.append(s[cur:i]); cur=i+1
        i+=1

def fix_select(s):
    out=[]; i=0
    while True:
        m=re.compile(r"\bselect\(").search(s,i)
        if not m: out.append(s[i:]); break
        out.append(s[i:m.start()])
        args,end=split_args(s,m.end()-1)
        args=[fix_select(a) for a in args]
        f,t,c=[a.strip() for a in args]
        out.append("select(%s, %s, %s)" % (c,t,f))
        i=end
    return "".join(out)

def convert(src):
    s = src
    # whole-file: select arg order (may span lines)
    s = fix_select(s)
    s = re.sub(r"\bmix\(", "lerp(", s)
    s = re.sub(r"\bfract\(", "frac(", s)
    s = re.sub(r"\binverseSqrt\(", "rsqrt(", s)
    # struct bodies: "name: type," -> "type name;"
    def struct_body(m):
        name, body = m.group(1), m.group(2)
        lines=[]
        for line in body.split("\n"):
            code, _, cm = line.partition("//")
            fs=[]
            for part in code.split(","):
                part=part.strip()
                if not part: continue
                fn_, ft = [x.strip() for x in part.split(":")]
                fs.append("%s %s;" % (ft, fn_))
            if fs or cm:
                lines.append("    " + " ".join(fs) + (("  //" + cm) if cm else ""))
        return "struct %s\n{\n%s\n};" % (name, "\n".join(lines))
    s = re.sub(r"struct\s+(\w+)\s*\{(.*?)\};", struct_body, s, flags=re.S)
    # consts
    def const(m):
        name,val=m.group(1),m.group(2)
        t = "uint" if val.endswith("u") else ("int" if re.fullmatch(r"-?\d+", val) else "float")
        return "static const %s %s = %s;" % (t,name,val)
    s = re.sub(r"^const\s+(\w+)\s*=\s*([^;]+);", const, s, flags=re.M)
    # functions: fn name(a: T, b: U) -> R {   ->   R name(T a, U b) {
    def fn(m):
        name, params, ret = m.group(1), m.group(2), m.group(3)
        ps=[]
        for p in [p for p in params.split(",") if p.strip()]:
            pn,pt=[x.strip() for x in p.split(":")]
            ps.append("%s %s" % (pt,pn))
        return "%s %s(%s)" % ((ret or "void").strip(), name, ", ".join(ps))
    s = re.sub(r"\bfn\s+(\w+)\s*\(([^)]*)\)\s*(?:->\s*([\w<>]+))?", fn, s)
    # var x: T = ...;  and  var x: T;
    s = re.sub(r"\bvar\s+(\w+)\s*:\s*([\w<>]+)\s*=", r"\2 \1 =", s)
    s = re.sub(r"\bvar\s+(\w+)\s*:\s*([\w<>]+)\s*;", r"\2 \1;", s)
    s = re.sub(r"\bswitch\s+([^{(][^{]*?)\s*\{", r"switch (\1) {", s)
    def cases(m):
        ind, vals = m.group(1), m.group(2)
        return ind + " ".join("case %s:" % v.strip() for v in vals.split(","))
    s = re.sub(r"^(\s*)case\s+([^:]+):", cases, s, flags=re.M)
    s = types(s)
    # Шум и зёрна зовутся сотни раз: без [noinline] slangc вставляет их тело в каждое
    # место вызова, и один материал занимает 2 МБ SPIR-V вместо 0,2 МБ (числа те же).
    for name in NOINLINE:
        s = re.sub(r"^(\w+ %s\()" % name, r"[noinline]\n\1", s, flags=re.M)
    s = s.replace("SPDX-License-Identifier: MPL-2.0", "SPDX-License-Identifier: MPL-2.0\n// Matsynth (github.com/xirtus/Matsynth), перенесено с WGSL на Slang для ReyVec машинно,\n// строка в строку: third_party/matsynth/port/wgsl2slang.py. Руками не править: правка —\n// в .wgsl рядом с solid.rs, потом port/check.sh (перенос и сверка с Rust).")
    return s

if __name__ == "__main__":
    print(convert(open(sys.argv[1], encoding="utf-8").read()))
