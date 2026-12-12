#!/usr/bin/env python3
"""Load every workflow the way GitHub does, and fail on a duplicate key.

    scripts/workflow-dup-keys.py [.github/workflows]

Why: PyYAML's default loader keeps the last of two identical keys and says nothing, so a step written with four `run:`
lines loads as a step with one. GitHub rejects the whole file instead, with zero jobs, which is what happened at the
first push after the repository went public - the workflow had been invalid since the commit that pasted the lines and
nobody could see it, because every run before that was rejected for billing before the file was parsed
(docs/DECISIONS.md entry 294).

This is the check that would have caught it. It rejects duplicates rather than collapsing them, names the file and the
line of the repeat, and prints the count of files it loaded so a green line is a measurement rather than silence.
"""
import sys
import os

try:
    import yaml
except ImportError:  # pragma: no cover - the row says which path ran
    print("workflow dup keys: PyYAML is not installed, so no workflow was loaded")
    sys.exit(1)


class RejectDuplicates(yaml.SafeLoader):
    pass


def _construct_mapping(loader, node, deep=False):
    seen = {}
    for key_node, _value in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in seen:
            raise ValueError(
                "%s:%d: the key %r is already defined at line %d"
                % (node.start_mark.name, key_node.start_mark.line + 1, key,
                   seen[key] + 1)
            )
        seen[key] = key_node.start_mark.line
    return yaml.SafeLoader.construct_mapping(loader, node, deep=deep)


RejectDuplicates.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _construct_mapping
)


def main(argv):
    root = argv[1] if len(argv) > 1 else ".github/workflows"
    files = sorted(
        os.path.join(root, f) for f in os.listdir(root)
        if f.endswith((".yml", ".yaml"))
    )
    if not files:
        print("workflow dup keys: no workflow file under %s" % root)
        return 1
    bad = 0
    for path in files:
        try:
            with open(path) as fh:
                yaml.load(fh, Loader=RejectDuplicates)
        except ValueError as e:
            print("workflow dup keys: %s" % e)
            bad += 1
        except yaml.YAMLError as e:
            print("workflow dup keys: %s does not load: %s" % (path, e))
            bad += 1
    if bad:
        print("workflow dup keys: %d of %d files would be rejected by GitHub" % (bad, len(files)))
        return 1
    print("workflow dup keys: %d workflow files load with no duplicate key" % len(files))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
