#!/usr/bin/env python3
"""Count how much of the Android SDK public API (android.*) the shim implements.

total        = public/protected members (ctor, method, field) in the SDK API signature list
               (AOSP frameworks/base core/api/current.txt, tag android-14.0.0_r1, downloaded on first use)
implemented  = members of tests/java-lib/src/android/** matched by (class, name, parameter count)
unimplemented stubs = members whose body throws UnsupportedOperationException("... not implemented ..."),
               plus every member listed in compat/throwing-members.txt. The list is read from the
               source, not inferred from a signature comparison: a member that throws is listed even
               when the name and arity also exist on a superclass (ScrollView#scrollTo is View's, and
               it throws here, so it is listed). To declare a throwing member the scanner cannot see
               (one that throws another exception type, say), add a line to compat/throwing-members.txt
               as Class#member/arity; a line naming a member we do not declare is an error.
An intentional no-op is a method whose body is only `// intentional no-op` (counted as implemented, listed).

  scripts/api-tracker.py            print the numbers
  scripts/api-tracker.py --update   also write them to compat/tracker.json (framework_apis)
This is a by-name-and-arity match, so it over-counts overloads that differ only by parameter type.
"""
import hashlib, json, os, re, subprocess, sys, base64, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
URL = "https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-14.0.0_r1/core/api/current.txt?format=TEXT"
CACHE = os.path.join(ROOT, "target", "tools", "current-android-14.txt")

def api_text():
    if not os.path.exists(CACHE):
        os.makedirs(os.path.dirname(CACHE), exist_ok=True)
        data = base64.b64decode(urllib.request.urlopen(URL, timeout=60).read())
        open(CACHE, "wb").write(data)
    return open(CACHE, encoding="utf-8").read()

def arity(params):
    params = params.strip()
    if not params:
        return 0
    depth = n = 0
    for ch in params:
        if ch in "<(": depth += 1
        elif ch in ">)": depth -= 1
        elif ch == "," and depth == 0: n += 1
    return n + 1

def parse_api(text):
    members = {}  # (class, kind, name, arity)
    pkg = cls = None
    for line in text.splitlines():
        m = re.match(r"package (\S+) \{", line)
        if m: pkg = m.group(1); continue
        m = re.match(r"  (?:public |protected |abstract |final |static |sealed )*(?:class|interface|enum|@interface) (\S+)", line)
        if m and not line.startswith("    "): cls = pkg + "." + m.group(1); continue
        m = re.match(r"    (ctor|method|field|enum_constant) (?:\w+ )*?(?:<[^>]*> )?(.*)", line)
        if m and cls and ("public" in line or "protected" in line):
            kind, rest = m.groups()
            if kind == "ctor":
                mm = re.match(r"(\w+)\((.*)\)", rest.split(" throws")[0].strip().split(" ")[-1] if False else rest.split(" throws")[0])
                name, ar = "<init>", arity(re.search(r"\((.*)\)", rest).group(1)) if "(" in rest else 0
            elif kind == "method":
                mm = re.search(r"(\w+)\((.*)\)", rest.split(" throws")[0])
                if not mm: continue
                name, ar = mm.group(1), arity(mm.group(2))
            else:
                name, ar = re.split(r"[ ;=]", rest.strip().split(" ")[-1] if False else rest.split(";")[0].split("=")[0].split()[-1])[0], -1
            members[(cls, kind if kind != "enum_constant" else "field", name, ar)] = True
    return members

def parse_ours():
    impl, stubs, noops, stored = set(), set(), set(), set()
    base = os.path.join(ROOT, "tests", "java-lib", "src")
    for d, _, fs in os.walk(os.path.join(base, "android")):
        for f in fs:
            src = open(os.path.join(d, f), encoding="utf-8").read()
            pkg = re.search(r"^package ([\w.]+);", src, re.M).group(1)
            top = f[:-5]
            cls = pkg + "." + top
            if not re.search(r"public\s+(?:abstract\s+|final\s+)*(?:class|interface)\s+" + top, src):
                continue
            # members: signature up to '{' or ';'
            for m in re.finditer(r"^    (public|protected)\s+([^;{=(]*?)(\w+)\s*\(([^)]*)\)\s*(?:throws [\w., ]+)?\s*([{;])", src, re.M):
                vis, pre, name, params, end = m.groups()
                ctor = name == top
                kind = "ctor" if ctor else "method"
                key = (cls, kind, "<init>" if ctor else name, arity(params))
                body = ""
                if end == "{":
                    depth, i = 1, m.end()
                    while depth and i < len(src):
                        depth += {"{": 1, "}": -1}.get(src[i], 0); i += 1
                    body = src[m.end():i]
                if "not implemented" in body and "UnsupportedOperationException" in body:
                    stubs.add(key)
                elif "intentional no-op" in body:
                    noops.add(key); impl.add(key)
                elif "stored, not drawn" in body or "stored, not called" in body:
                    # The member exists and remembers a value, so it is not a stub; but nothing draws
                    # what it remembers, and the tracker has to say so rather than count it as done.
                    stored.add(key); impl.add(key)
                else:
                    impl.add(key)
            for m in re.finditer(r"^    public\s+(?:static\s+)?(?:final\s+)?[\w<>\[\]., ]+?\s+(\w+)\s*(?:=|;)", src, re.M):
                impl.add((cls, "field", m.group(1), -1))
    return impl, stubs, noops, stored

def declared_throwing():
    """Members that throw but whose body the scanner does not read as a stub. Class#member/arity."""
    p = os.path.join(ROOT, "compat", "throwing-members.txt")
    out = set()
    if not os.path.exists(p):
        return out
    for n, line in enumerate(open(p, encoding="utf-8"), 1):
        line = line.split("#")[0].strip()
        if not line:
            continue
        m = re.match(r"([\w.$]+)#([\w<>]+)/(\d+)$", line)
        if not m:
            sys.exit("throwing-members.txt:%d: expected Class#member/arity, got %r" % (n, line))
        cls, name, ar = m.group(1), m.group(2), int(m.group(3))
        out.add((cls, "ctor" if name == "<init>" else "method", name, ar))
    return out

def weighted(usage_path, impl, stubs):
    """Share of android.* CALLS (not distinct methods) that hit an implemented API. Input: lines
    '<count>\\t<dex method sig>' from `JAVAUSE_ANDROID_OUT=f cargo run -p anyandroid-vm --example javause -- apps...`."""
    tot = hit = stub = 0
    missing = {}
    for line in open(usage_path, encoding="utf-8"):
        n, sig = line.rstrip("\n").split("\t", 1)
        n = int(n)
        m = re.match(r"L([^;]+);->([^(]+)\((.*?)\)", sig)
        if not m: continue
        cls = m.group(1).replace("/", ".").replace("$", ".")
        name = m.group(2)
        ar = len(re.findall(r"\[*(?:L[^;]+;|[ZBSCIJFD])", m.group(3)))
        key = (cls, "ctor" if name == "<init>" else "method", name, ar)
        tot += n
        if key in impl and key not in stubs: hit += n
        else:
            if key in stubs: stub += n
            missing["%s#%s/%d" % (cls, name, ar)] = n
    top = sorted(missing.items(), key=lambda kv: -kv[1])[:25]
    return {"android_calls": tot, "implemented_calls": hit,
            "call_weighted_percent": round(100.0 * hit / tot, 3) if tot else None,
            "calls_hitting_throwing_stubs": stub,
            "top_missing_by_calls": top}

def main():
    api = parse_api(api_text())
    impl, stubs, noops, stored = parse_ours()
    declared = declared_throwing()
    unknown = sorted(declared - impl - stubs)
    if unknown:
        sys.exit(
            "throwing-members.txt names members this shim does not declare: "
            + ", ".join("%s#%s/%d" % k for k in unknown)
        )
    stubs = stubs | declared
    hit = {k for k in impl if k in api}
    total = len(api)
    classes_total = len({k[0] for k in api})
    classes_impl = len({k[0] for k in hit})
    res = {
        "implemented": len(hit), "total": total,
        "percent": round(100.0 * len(hit) / total, 3),
        "classes_with_any_member": classes_impl, "classes_total": classes_total,
        "stubs_that_throw": len(stubs),
        "how_a_stub_is_listed": "the member's body throws UnsupportedOperationException with 'not implemented in AnyAndroid' in the message, or the member is named in compat/throwing-members.txt; listed whether or not the name and arity also exist on a superclass",
        "unimplemented_stubs_not_in_this_class_api": sorted(
            "%s#%s/%d" % (k[0], k[2], k[3]) for k in stubs if k not in api
        ),
        "intentional_no_ops": sorted("%s#%s" % (k[0], k[2]) for k in noops if k in api),
        "source": "AOSP frameworks/base core/api/current.txt @ android-14.0.0_r1 (public+protected ctor/method/field, by name and arity)",
        "how_stored_not_drawn_is_listed": "the member's body carries the marker comment 'stored, not drawn' (a value nothing draws) or 'stored, not called' (a listener nothing calls) and says what it stores and what would use it. The member is implemented, so it is not a throwing stub, but it is named here so nothing reads as working when it only remembers a value",
        "stored_not_drawn": sorted("%s#%s/%d" % (k[0], k[2], k[3]) for k in stored),
        "unimplemented_stubs": sorted("%s#%s/%d" % (k[0], k[2], k[3]) for k in stubs),
    }
    if "--usage" in sys.argv:
        res["call_weighted"] = weighted(sys.argv[sys.argv.index("--usage") + 1], impl, stubs)
    print(json.dumps(res, indent=2))
    if "--update" in sys.argv:
        p = os.path.join(ROOT, "compat", "tracker.json")
        t = json.load(open(p))
        t["framework_apis"] = res
        json.dump(t, open(p, "w"), indent=2); open(p, "a").write("\n")

main()
