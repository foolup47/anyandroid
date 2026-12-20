#!/usr/bin/env python3
"""Fixtures for the API tracker's parsers: the shapes that have already fooled it, pinned.

The tracker has now reported a wrong number twice, and each time the cause was a shape the parser had
no fixture for. This drives `parse_api` and `parse_ours` with a synthetic signature list and a
synthetic shim tree, so every shape that has cost us a number is pinned by an assertion instead of by
the tree happening to contain it.

    scripts/api-tracker-test.py

Each case prints one line. A case that fails prints what the parser actually produced, so a failure
says what shape broke rather than only that a number moved. Exit status is 1 if any case fails.

The fixtures are not a copy of current.txt: they are the smallest text that has each shape, so a
change in the real file cannot silently stop exercising the shape.
"""
import importlib.util
import os
import shutil
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load_tracker():
    path = os.path.join(ROOT, "scripts", "api-tracker.py")
    spec = importlib.util.spec_from_file_location("api_tracker", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# A signature list in the shape of AOSP's core/api/current.txt: `package x {`, headers at two spaces,
# members at four, one closing brace per class and one for the package.
FIXTURE_API = """\
package fixture.pkg {

  public class Plain {
    ctor public Plain();
    method public int plainMember();
    method public void mixed(java.util.Map<String, java.util.List<String>> map, int[] xs, int n);
  }

  @UiContext public class Annotated extends Plain {
    method public int annotatedMember();
  }

  @RequiresApi(21) public class AnnotatedWithArgs extends Plain {
    method public int annotatedWithArgsMember();
  }

  public enum Colour {
    enum_constant public static final fixture.pkg.Colour RED;
    method public int colourMember();
  }

  public interface Thing {
    method public void thingMember();
  }

  public class Super {
    method public int inheritedMember();
  }

  public class Sub extends Super {
    method public int subOwnMember();
  }

  public class InterfaceImpl implements Thing {
    method public void implOwnMember();
  }

  public class Base2 {
    method public int baseOwnMember();
  }

  public class Derived2 extends Base2 {
    method public int descMember();
  }

  public class Derived3 extends Base2 {
    method public int orphanMember();
  }

  public class Absent extends Base2 {
    method public int absentMember();
  }
}
"""

# The shim side, in the shape parse_ours reads: `package x;` then a public class at column 0 and
# members at four spaces.
FIXTURE_SHIM = {
    "android/fixture/pkg/Plain.java": """\
package fixture.pkg;

public class Plain {
    public Plain() {
    }

    public int plainMember() {
        return 1;
    }

    public void mixed(java.util.Map<String, java.util.List<String>> map, int[] xs, int n) {
    }
}
""",
    "android/fixture/pkg/Annotated.java": """\
package fixture.pkg;

public class Annotated extends Plain {
    public int annotatedMember() {
        return 2;
    }
}
""",
    "android/fixture/pkg/Sub.java": """\
package fixture.pkg;

public class Sub extends Super {
    public int inheritedMember() {
        return 3;
    }

    public int subOwnMember() {
        return 4;
    }
}
""",
    "android/fixture/pkg/InterfaceImpl.java": """\
package fixture.pkg;

public class InterfaceImpl implements Thing {
    public void thingMember() {
    }

    public void implOwnMember() {
    }
}
""",
    "android/fixture/pkg/Base2.java": """\
package fixture.pkg;

public class Base2 {
    public int baseOwnMember() {
        return 5;
    }

    public int descMember() {
        return 6;
    }

    public int absentMember() {
        return 9;
    }

    public int orphanMember() {
        return 10;
    }
}
""",
    "android/fixture/pkg/Derived2.java": """\
package fixture.pkg;

public class Derived2 extends Base2 {
    public int derivedOwnMember() {
        return 7;
    }
}
""",
    "android/fixture/pkg/Derived3.java": """\
package fixture.pkg;

public class Derived3 {
    public int derived3OwnMember() {
        return 8;
    }
}
""",
    "android/fixture/pkg/Throwing.java": """\
package fixture.pkg;

public class Throwing {
    public int throwingMember() {
        throw new UnsupportedOperationException("throwingMember not implemented in AnyAndroid");
    }

    public void storedMember(int listener) {
        // stored, not called
    }
}
""",
}

failures = []
ran = [0]


def case(name, got, want, note=""):
    # The count is printed by the test, never typed into a document: a hand-typed figure in this chain
    # has been wrong three times, and this is the one number that can be printed instead.
    ran[0] += 1
    if got == want:
        print("ok    %s" % name)
    else:
        print("FAIL  %s%s" % (name, (": " + note) if note else ""))
        print("      got  %r" % (got,))
        print("      want %r" % (want,))
        failures.append(name)


def main():
    tracker = load_tracker()
    api, parents = tracker.parse_api(FIXTURE_API)

    # The four header shapes, each pinning that the members below a header are charged to that header.
    case("plain header: a member lands on its own class",
         ("fixture.pkg.Plain", "method", "plainMember", 0) in api, True)
    case("plain header: a ctor is a ctor",
         ("fixture.pkg.Plain", "ctor", "<init>", 0) in api, True)
    # This is the defect that made the count 210 instead of 289: the header of an annotated class never
    # matched, so its members were charged to whichever class had matched last.
    case("annotated header: a member lands on the annotated class, not the one before it",
         ("fixture.pkg.Annotated", "method", "annotatedMember", 0) in api, True,
         "the annotated-header defect (docs/DECISIONS.md entry 62)")
    case("annotated header: the previous class did not absorb it",
         ("fixture.pkg.Plain", "method", "annotatedMember", 0) in api, False)
    case("annotated header with arguments",
         ("fixture.pkg.AnnotatedWithArgs", "method", "annotatedWithArgsMember", 0) in api, True)
    case("enum header: an enum constant is a field",
         ("fixture.pkg.Colour", "field", "RED", -1) in api, True)
    case("enum header: a member below it lands on the enum",
         ("fixture.pkg.Colour", "method", "colourMember", 0) in api, True)
    case("interface header: a member lands on the interface",
         ("fixture.pkg.Thing", "method", "thingMember", 0) in api, True)
    # Arity is a comma count outside generics and arrays; a fixture with both in one signature is the
    # only thing that would catch a regression to `params.count(",")`.
    case("arity: three parameters, one with two commas inside generics",
         ("fixture.pkg.Plain", "method", "mixed", 3) in api, True)
    case("arity: no parameters is zero",
         ("fixture.pkg.Plain", "method", "plainMember", 0) in api, True)

    shim = tempfile.mkdtemp(prefix="api-tracker-fixtures-")
    try:
        for rel, text in FIXTURE_SHIM.items():
            path = os.path.join(shim, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "w", encoding="utf-8", newline="\n").write(text)
        impl, stubs, noops, stored, ours_parents = tracker.parse_ours(shim)
    finally:
        shutil.rmtree(shim)

    case("shim: a plain member is implemented",
         ("fixture.pkg.Plain", "method", "plainMember", 0) in impl, True)
    case("shim: a body that throws 'not implemented in AnyAndroid' is a stub",
         ("fixture.pkg.Throwing", "method", "throwingMember", 0) in stubs, True)
    case("shim: 'stored, not called' is implemented and recorded",
         (("fixture.pkg.Throwing", "method", "storedMember", 1) in impl,
          ("fixture.pkg.Throwing", "method", "storedMember", 1) in stored), (True, True))

    # The matching axis. A member our shim declares on a subclass can only match the API member the
    # signature list declares on an ancestor, and the parser used to discard `extends`/`implements`, so
    # this is the shape behind EditText#length and EditText#onKeyDown reading "not in api".
    resolver = getattr(tracker, "resolve_members", None)
    if resolver is None:
        print("FAIL  matching: the tool has no resolution step, so nothing below can be checked")
        failures.append("matching: no resolution step")
    else:
        res = resolver(api, parents, impl, stubs, ours_parents)
        hit = res["hit"]
        case("matching: a member declared on the class itself matches",
             ("fixture.pkg.Plain", "method", "plainMember", 0) in hit, True)
        case("matching: a member declared on a subclass matches the ancestor's API member",
             ("fixture.pkg.Super", "method", "inheritedMember", 0) in hit, True)
        case("matching: a member declared on a class implementing an interface matches the interface's member",
             ("fixture.pkg.Thing", "method", "thingMember", 0) in hit, True)
        case("matching: the chain between our class and the declaring ancestor is reported",
             [c for k, a, c in res["through_an_ancestor"] if k[2] == "inheritedMember"],
             [["fixture.pkg.Sub", "fixture.pkg.Super"]])
        case("matching: the chain through an interface is reported",
             [c for k, a, c in res["through_an_ancestor"] if k[2] == "thingMember"],
             [["fixture.pkg.InterfaceImpl", "fixture.pkg.Thing"]])
        # The negative half of the rule, and the reason it is upward only: our base class declaring a
        # member does not cover an API member the SDK declares on a descendant, because a call on the
        # descendant is a different implementation. It must stay unmatched and be named in its own
        # category rather than counted.
        case("matching: a base class's member does NOT cover an API member declared on a descendant",
             ("fixture.pkg.Derived2", "method", "descMember", 0) in hit, False)
        # The descendant category has three states, and the middle one is the reason it exists: a member
        # our shim declares on an ancestor of the API's declaring class is found by the VM's own upward
        # resolution, so it works at run time and must not read as a gap. It stays out of the count.
        by_name = {"%s#%s/%d" % (k[0], k[2], k[3]): r for k, child, r in res["declared_on_a_descendant"]}
        case("matching: the descendant category names the member",
             sorted(by_name), ["fixture.pkg.Base2#absentMember/0", "fixture.pkg.Base2#descMember/0",
                               "fixture.pkg.Base2#orphanMember/0"])
        case("matching: reachable by dispatch when our class is on the chain from the API's class",
             by_name.get("fixture.pkg.Base2#descMember/0"), True)
        case("matching: not reachable when our hierarchy has the API's class without that chain",
             by_name.get("fixture.pkg.Base2#orphanMember/0"), False)
        case("matching: not established when our hierarchy does not contain the API's class",
             by_name.get("fixture.pkg.Base2#absentMember/0"), None)
        case("matching: a member in the descendant category is never counted",
             [k for k in hit if k[2] in ("descMember", "orphanMember", "absentMember")], [])

    print("")
    if failures:
        print("api-tracker-test: %d of %d cases failed: %s" % (len(failures), ran[0], ", ".join(failures)))
        return 1
    print("api-tracker-test: %d cases passed" % ran[0])
    return 0


if __name__ == "__main__":
    sys.exit(main())
