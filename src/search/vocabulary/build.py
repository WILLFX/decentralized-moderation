"""Compile reviewed discovery routes without importing or executing OntoDAG."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
REVISION = "efb66ff92e7f236974a037ba867965eb4497e1b0"
VERSION = 1
FIELDS = "id|source|label|aliases|topics|parents|extended|decision"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def items(field):
    values = field.split(",") if field else []
    require(len(values) == len(set(values)) and all(values), f"Duplicate or empty value in {field}")
    return values


def upstream(repo, path):
    return subprocess.check_output(
        ["git", "-C", repo, "show", f"{REVISION}:{path}"]
    ).decode("utf-8")


def verify_sources(repo, rows, notice):
    require(upstream(repo, "LICENSE") == notice, "Review the upstream license")
    packs = {}
    for key, row in rows.items():
        pack, name = row["source"].split(":")
        if pack not in packs:
            module = "core_ontology" if pack == "core" else f"domain/{pack}"
            tree = ast.parse(upstream(repo, f"src/ontodag/{module}.py"))
            target = "CORE" if pack == "core" else "PACK"
            assignment, = (a for a in tree.body if isinstance(a, ast.Assign)
                           and any(isinstance(t, ast.Name) and t.id == target for t in a.targets))
            packs[pack] = dict(ast.literal_eval(assignment.value))
        parents = packs[pack][name]
        for parent in row["parents"]:
            require(rows[parent]["source"].split(":")[1] in parents,
                    f"{key} → {parent} is not an asserted edge in {pack}")


def read_rows():
    lines = (HERE / f"v{VERSION}.psv").read_text(encoding="utf-8").splitlines()
    require(lines[0] == FIELDS and 1 <= len(lines) - 1 <= 256, "Invalid vocabulary header or size")
    rows, names, terms = {}, set(), {}
    for line in lines[1:]:
        row = dict(zip(FIELDS.split("|"), line.split("|"), strict=True))
        key, source = row["id"], row["source"]
        require(re.fullmatch(r"c[0-9]{3,}", key) and key not in rows, f"Invalid or duplicate ID {key}")
        require(re.fullmatch(r"[a-z]+:[a-z0-9-]+", source) and source.split(":")[1] not in names,
                f"{key} invalid or duplicate source")
        names.add(source.split(":")[1])
        require(row["decision"].strip(), f"{key} needs a review decision")
        for field in ("aliases", "topics", "parents", "extended"):
            row[field] = items(row[field])
        # Restrict this first vocabulary to portable English spellings. Search
        # still normalizes arbitrary publisher labels with its own Unicode rules.
        label = row["label"].lower()
        inputs = [label, *row["aliases"]]
        require(label in row["topics"] and label not in row["aliases"], f"{key} label mismatch")
        require(set(row["topics"]) <= set(inputs), f"{key} unreviewed lookup expression")
        for term in inputs:
            require(term.isascii() and term.isprintable() and 1 <= len(term) <= 64
                    and term == " ".join(term.lower().split()), f"{key} noncanonical term {term!r}")
            require(term not in terms, f"{key} ambiguous spelling {term!r}")
            terms[term] = key
        rows[key] = row
    return rows


def compile_rows(rows):
    # Review every reachable ancestor. Only explicit multi-hop paths go to Search.
    seen = set()

    def visit(key, trail):
        require(key in rows and key not in trail, f"Unknown parent or cycle {trail} → {key}")
        if key not in seen:
            for parent in rows[key]["parents"]:
                visit(parent, trail + [key])
            seen.add(key)

    result = {}
    for key, row in sorted(rows.items()):
        visit(key, [])
        result[key] = {k: row[k] for k in ("label", "aliases", "topics")}
        result[key]["paths"] = []
    for child, row in sorted(rows.items()):
        for path in row["parents"] + row["extended"]:
            chain = [child, *path.split(">")]
            require(len(chain) <= 4 and (path in row["parents"] or len(chain) > 2),
                    f"{child} invalid route {path}")
            for pos, parent in enumerate(chain[1:]):
                require(parent in rows[chain[pos]]["parents"], f"{child} invalid hop to {parent}")
                if pos:
                    require(">".join(chain[1:pos+2]) in row["extended"],
                            f"{child} missing route prefix to {parent}")
            result[chain[-1]]["paths"].append(chain[-2::-1])
    for key, concept in result.items():
        paths = concept["paths"]
        paths.sort(key=lambda p: (len(p), p))
        targets = {key, *(p[-1] for p in paths)}
        require(len(targets) == 1 + len(paths), f"{key} duplicate destination")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", help="Verify asserted edges against a local OntoDAG Git repository")
    parser.add_argument("--write", action="store_true", help="Create a new snapshot without overwriting")
    args = parser.parse_args()
    rows = read_rows()
    concepts = compile_rows(rows)
    notice = (HERE / "LICENSE.ontodag").read_text(encoding="utf-8")
    require(hashlib.sha1(b"blob %d\0" % len(notice.encode()) + notice.encode()).hexdigest()
            == "f219e8ef1957fe49c24726897dc30ad191890624", "License differs from pinned Git blob")
    if args.upstream:
        verify_sources(args.upstream, rows, notice)
    snapshot = dict(schema=1, version=VERSION, source=f"petfold/ontodag@{REVISION}",
                    notice=notice, concepts=concepts)
    data = (json.dumps(snapshot, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    require(len(data) <= 65536, "Snapshot exceeds 64 KiB")
    output = HERE / f"v{VERSION}.json"
    if args.write:
        with output.open("xb") as f:
            f.write(data)
    require(output.read_bytes() == data, "Snapshot differs from reviewed source")
    if not args.write:
        expected = output.with_suffix(".sha256").read_text(encoding="ascii").strip()
        require(hashlib.sha256(data).hexdigest() == expected, "Unapproved vocabulary snapshot")
    print(f"{len(rows)} concepts, {sum(len(c['paths']) for c in concepts.values())} routes, "
          f"{len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
