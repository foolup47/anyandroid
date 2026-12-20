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
    parents = {}  # class -> [superclass and interfaces, fully qualified, in the order written]
    pkg = cls = None
    for line in text.splitlines():
        m = re.match(r"package (\S+) \{", line)
        if m: pkg = m.group(1); continue
        # Annotations come before the modifiers in current.txt (`@UiContext public class Activity`), and a
        # class header this parser does not recognise leaves its members charged to the previous class:
        # every android.app.Activity member was counted against whatever class preceded it, which is why
        # the count did not move when Activity gained a member (docs/DECISIONS.md entry 62).
        m = re.match(r"  (?:@[\w.]+(?:\([^)]*\))?\s+)*(?:public |protected |abstract |final |static |sealed )*(?:class|interface|enum|@interface) (\S+)(.*)", line)
        if m and not line.startswith("    "):
            cls = pkg + "." + m.group(1)
            # `extends` and `implements` are the only hierarchy the signature list gives us, and a
            # member our shim declares on a subclass can only be found through them.
            tail = m.group(2).split("{")[0]
            names = re.findall(r"[\w.$]+", tail.replace("extends", " ").replace("implements", " "))
            parents[cls] = [(n if "." in n else pkg + "." + n) for n in names]
            continue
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
    return members, parents

def ancestors(parents, cls):
    """The ancestors of a class in the signature list, nearest first, as (class, chain) pairs.

    The chain starts at the class and ends at the ancestor, so a report can print the path a member
    resolved through.
    """
    out, seen = [], {cls}
    frontier = [(p, [cls, p]) for p in parents.get(cls, [])]
    while frontier:
        nxt = []
        for anc, chain in frontier:
            if anc in seen:
                continue
            seen.add(anc)
            out.append((anc, chain))
            for p in parents.get(anc, []):
                if p not in seen:
                    nxt.append((p, chain + [p]))
        frontier = nxt
    return out

def descendants(parents, cls):
    """Classes that inherit from cls, nearest first: the reverse of `ancestors`."""
    kids = {}
    for child, ps in parents.items():
        for par in ps:
            kids.setdefault(par, []).append(child)
    out, seen, frontier = [], {cls}, list(kids.get(cls, []))
    while frontier:
        nxt = []
        for child in frontier:
            if child in seen:
                continue
            seen.add(child)
            out.append(child)
            nxt.extend(kids.get(child, []))
        frontier = nxt
    return out

def dispatch_reach(ours_parents, api_class, our_class):
    """Can a call on a receiver of `api_class` reach our declaration on `our_class`?

    Walks up from the API's declaring class through OUR own class chain, because that is the chain the
    VM resolves on: `resolve_named` in crates/vm/src/vm.rs walks the receiver's superclasses and then
    interfaces, so a member our shim declares on an ancestor of the API's declaring class is found at
    run time even though the API declares it lower down. True, False, or None when our hierarchy does
    not contain the API's declaring class and nothing can be established.
    """
    if api_class not in ours_parents:
        return None
    seen, cur = set(), api_class
    while cur and cur not in seen:
        if cur == our_class:
            return True
        seen.add(cur)
        ps = ours_parents.get(cur)
        if not ps:
            return False
        cur = ps[0]
    return False

def resolve_members(api, parents, impl, stubs=(), ours_parents=None):
    """Where each member our shim declares lands in the API.

    The rule (docs/DECISIONS.md entry 62): a member counts as covered when the API declares it on the
    class our shim declares it on, or on an ancestor of that class in the signature list, following the
    signature list's own extends and implements. The resolution runs upward only: our shim declaring a
    member on a class does not cover an API member the SDK declares on a descendant of that class,
    because a call on the descendant is a different implementation. A member in that position is
    counted nowhere and named in its own category instead.
    """
    hit, through, unresolved = set(), [], []
    for key in impl:
        if key in api:
            hit.add(key)
            continue
        for anc, chain in ancestors(parents, key[0]):
            candidate = (anc,) + key[1:]
            if candidate in api:
                hit.add(candidate)
                through.append((key, candidate, chain))
                break
        else:
            unresolved.append(key)
    on_a_descendant = []
    for key in unresolved:
        for child in descendants(parents, key[0]):
            if (child,) + key[1:] in api:
                on_a_descendant.append((key, child, dispatch_reach(ours_parents, child, key[0])))
                break
    stub_unresolved = []
    for key in stubs:
        if key in api:
            continue
        if any((anc,) + key[1:] in api for anc, _ in ancestors(parents, key[0])):
            continue
        stub_unresolved.append(key)
    by_api_class = {}
    for key in hit:
        by_api_class[key[0]] = by_api_class.get(key[0], 0) + 1
    ours_parents = ours_parents or {}
    return {
        "hit": hit,
        "through_an_ancestor": through,
        "unresolved": unresolved,
        "declared_on_a_descendant": on_a_descendant,
        "stubs_not_in_api": stub_unresolved,
        "by_api_declaring_class": by_api_class,
    }

def resolution_text(api, parents, impl, stubs, res):
    """The reviewable listing: every resolved member, where the API declares it, and the path."""
    lines = [
        "# API tracker resolution listing (generated by scripts/api-tracker.py --update)",
        "#",
        "# A member counts as covered when the API declares it on the class our shim declares it on, or",
        "# on an ancestor of that class in the signature list (docs/DECISIONS.md entry 62). The resolution",
        "# runs upward only; a member the API declares on a descendant is not covered and is listed at the",
        "# bottom in its own category.",
        "#",
        "# Every resolved member, then the ones that resolved through an ancestor with the path, then a",
        "# count grouped by the class that actually declares the API member.",
        "",
        "[resolved members] %d" % len(res["hit"]),
    ]
    lines += ["%s#%s/%d" % (k[0], k[2], k[3]) for k in sorted(res["hit"])]
    lines += ["", "[resolved through an ancestor] %d" % len(res["through_an_ancestor"])]
    for key, api_key, chain in sorted(res["through_an_ancestor"]):
        lines.append("%s#%s/%d -> %s#%s/%d  (chain: %s)" % (
            key[0], key[2], key[3], api_key[0], api_key[2], api_key[3], " -> ".join(chain)))
    lines += ["", "[count by the class that declares the API member] %d classes" % len(res["by_api_declaring_class"])]
    for cls, n in sorted(res["by_api_declaring_class"].items(), key=lambda kv: (-kv[1], kv[0])):
        lines.append("%4d  %s" % (n, cls))
    reachable = [(k, c) for k, c, r in res["declared_on_a_descendant"] if r]
    unknown = [(k, c) for k, c, r in res["declared_on_a_descendant"] if r is None]
    gaps = [(k, c) for k, c, r in res["declared_on_a_descendant"] if r is False]
    lines += ["", "[reachable by dispatch, declared on an ancestor of the API's declaring class: "
              "not covered by the count, works at run time] %d" % len(reachable)]
    for key, child in sorted(reachable):
        lines.append("%s#%s/%d  (the API declares it on %s, a descendant of our class; our declaration "
                     "is on the chain the VM resolves up, so a call on a receiver of %s finds it)"
                     % (key[0], key[2], key[3], child, child))
    lines += ["", "[declared on a descendant, dispatch not established: counted nowhere] %d" % len(unknown)]
    for key, child in sorted(unknown):
        lines.append("%s#%s/%d  (the API declares it on %s; our hierarchy does not contain %s, so "
                     "whether a call reaches our declaration is not established)"
                     % (key[0], key[2], key[3], child, child))
    lines += ["", "[declared on a descendant and NOT reachable by dispatch: a real gap, counted nowhere] %d"
              % len(gaps)]
    for key, child in sorted(gaps):
        lines.append("%s#%s/%d  (the API declares it on %s; our declaration is not on that chain)"
                     % (key[0], key[2], key[3], child))
    lines += ["", "[throwing stubs that resolve nowhere in the API] %d" % len(res["stubs_not_in_api"])]
    lines += ["%s#%s/%d" % (k[0], k[2], k[3]) for k in sorted(res["stubs_not_in_api"])]
    return "\n".join(lines) + "\n"

IMPORT = re.compile(r"^import\s+(?:static\s+)?([\w.]+);", re.M)

def our_parents_of(src, pkg, top):
    """The superclass and interfaces our own source declares, resolved to fully qualified names.

    Simple names are resolved through the file's imports and then the same package; a name that
    resolves to neither still gets a same-package guess, which cannot make a dispatch claim true when
    it is false, because the guess names a class our shim does not have.
    """
    m = re.search(r"public\s+(?:abstract\s+|final\s+)*(?:class|interface)\s+" + re.escape(top) + r"\b([^{]*)", src)
    if not m:
        return []
    imports = {i.rsplit(".", 1)[-1]: i for i in IMPORT.findall(src)}
    names = re.findall(r"[\w.$]+", m.group(1).replace("extends", " ").replace("implements", " "))
    return [(n if "." in n else imports.get(n, pkg + "." + n)) for n in names]

def parse_ours(base=None):
    impl, stubs, noops, stored = set(), set(), set(), set()
    ours_parents = {}
    base = base or os.path.join(ROOT, "tests", "java-lib", "src")
    for d, _, fs in os.walk(os.path.join(base, "android")):
        for f in fs:
            src = open(os.path.join(d, f), encoding="utf-8").read()
            pkg = re.search(r"^package ([\w.]+);", src, re.M).group(1)
            top = f[:-5]
            cls = pkg + "." + top
            if not re.search(r"public\s+(?:abstract\s+|final\s+)*(?:class|interface)\s+" + top, src):
                continue
            ours_parents[cls] = our_parents_of(src, pkg, top)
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
    return impl, stubs, noops, stored, ours_parents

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
    api, parents = parse_api(api_text())
    impl, stubs, noops, stored, ours_parents = parse_ours()
    declared = declared_throwing()
    unknown = sorted(declared - impl - stubs)
    if unknown:
        sys.exit(
            "throwing-members.txt names members this shim does not declare: "
            + ", ".join("%s#%s/%d" % k for k in unknown)
        )
    stubs = stubs | declared
    res_members = resolve_members(api, parents, impl, stubs, ours_parents)
    hit = res_members["hit"]
    total = len(api)
    classes_total = len({k[0] for k in api})
    classes_impl = len({k[0] for k in hit})
    res = {
        "implemented": len(hit), "total": total,
        "percent": round(100.0 * len(hit) / total, 3),
        "classes_with_any_member": classes_impl, "classes_total": classes_total,
        "stubs_that_throw": len(stubs),
        "how_a_stub_is_listed": "the member's body throws UnsupportedOperationException with 'not implemented in AnyAndroid' in the message, or the member is named in compat/throwing-members.txt; listed whether or not the name and arity also exist on a superclass",
        "how_a_member_resolves": "a member counts as covered when the API declares it on the class our shim declares it on, or on an ancestor of that class in the signature list, following the signature list's own extends and implements; the resolution runs upward only, so a member the API declares on a descendant of our class is not covered and is named in unimplemented_stubs_not_in_this_class_api only if it is also a stub",
        "resolved_through_an_ancestor_count": len(res_members["through_an_ancestor"]),
        "resolved_through_an_ancestor": sorted(
            "%s#%s/%d -> %s#%s/%d (chain: %s)" % (k[0], k[2], k[3], a[0], a[2], a[3], " -> ".join(c))
            for k, a, c in res_members["through_an_ancestor"]
        ),
        "resolved_by_api_declaring_class": dict(sorted(res_members["by_api_declaring_class"].items())),
        "declared_on_a_descendant_reachable_by_dispatch": sorted(
            "%s#%s/%d (the API declares it on %s, a descendant of our class; our declaration is on the "
            "chain the VM resolves up, so a call on a receiver of %s finds it)"
            % (k[0], k[2], k[3], child, child)
            for k, child, r in res_members["declared_on_a_descendant"] if r
        ),
        "declared_on_a_descendant_dispatch_not_established": sorted(
            "%s#%s/%d (the API declares it on %s; our hierarchy does not contain %s)"
            % (k[0], k[2], k[3], child, child)
            for k, child, r in res_members["declared_on_a_descendant"] if r is None
        ),
        "declared_on_a_descendant_not_covered": sorted(
            "%s#%s/%d (the API declares it on %s; our declaration is not on that chain)"
            % (k[0], k[2], k[3], child)
            for k, child, r in res_members["declared_on_a_descendant"] if r is False
        ),
        "unimplemented_stubs_not_in_this_class_api": sorted(
            "%s#%s/%d" % (k[0], k[2], k[3]) for k in res_members["stubs_not_in_api"]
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
        t = json.load(open(p, encoding="utf-8"))
        t["framework_apis"] = res
        json.dump(t, open(p, "w", encoding="utf-8", newline="\n"), indent=2); open(p, "a", encoding="utf-8").write("\n")
        listing = os.path.join(ROOT, "compat", "api-resolution.txt")
        open(listing, "w", encoding="utf-8", newline="\n").write(resolution_text(api, parents, impl, stubs, res_members))
        print("wrote %s" % listing, file=sys.stderr)

if __name__ == "__main__":
    main()
