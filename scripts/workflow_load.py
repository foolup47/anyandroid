#!/usr/bin/env python3
"""Load a workflow the way GitHub does, with one implementation for every caller.

GitHub rejects a whole workflow file when one mapping repeats a key, and runs nothing. PyYAML's default loader keeps
the last value and says nothing, so a step written with four `run:` lines loads as a step with one and a textual scan
of the file counts four commands GitHub never runs. That is what happened at the first push after the repository went
public (docs/DECISIONS.md entry 294).

Two callers read this module, so the two cannot disagree: `scripts/workflow-dup-keys.py`, the gate row over every
workflow file, and `scripts/row-parity.py`, which refuses to compare a file GitHub would reject.
"""
import os

import yaml

# What parsed the workflows, printed rather than assumed: a parse is a measurement, and a reader of the log should know
# which implementation made it (docs/DECISIONS.md entry 319). Both callers of this module print this line.
print("workflow_load: PyYAML {} is what parsed these workflows".format(getattr(yaml, "__version__", "unknown")))


class DuplicateKey(ValueError):
    pass


class RejectDuplicates(yaml.SafeLoader):
    pass


def _construct_mapping(loader, node, deep=False):
    seen = {}
    for key_node, _value in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in seen:
            raise DuplicateKey(
                "%s:%d: the key %r is already defined at line %d"
                % (node.start_mark.name, key_node.start_mark.line + 1, key, seen[key] + 1)
            )
        seen[key] = key_node.start_mark.line
    return yaml.SafeLoader.construct_mapping(loader, node, deep=deep)


RejectDuplicates.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _construct_mapping
)


def load(path):
    """Return the parsed document, or raise DuplicateKey / yaml.YAMLError."""
    with open(path, encoding="utf-8") as fh:
        return yaml.load(fh, Loader=RejectDuplicates)


def check(path):
    """Return None when the file would load, or a one-line reason when GitHub would reject it."""
    try:
        load(path)
    except DuplicateKey as e:
        return str(e)
    except yaml.YAMLError as e:
        return "%s does not load: %s" % (path, e)
    return None


def check_dir(root):
    """Return (files, [(path, reason)]) for every workflow under root."""
    files = sorted(
        os.path.join(root, f) for f in os.listdir(root) if f.endswith((".yml", ".yaml"))
    )
    return files, [(p, r) for p, r in ((p, check(p)) for p in files) if r]
