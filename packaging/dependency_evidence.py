"""Inspect the full locked Cargo graph (all platforms and dependency kinds)."""
import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
VENDORED = {"deadlock-core", "deadlock-data", "deadlock-memory", "deadlock-reader"}
FORBIDDEN = re.compile(r"source2(?:[-_]rs)?|valveprotos|haste[-_]", re.I)


def disallowed(name, source, workspace_member):
    if FORBIDDEN.search(name) or FORBIDDEN.search(source or ""):
        return True
    if source is None:
        return not workspace_member
    return source != CRATES_IO

def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def inventory(metadata):
    packages = metadata["packages"]
    nodes = metadata["resolve"]["nodes"]
    by_id = {p["id"]: p for p in packages}
    if not packages or len(by_id) != len(packages) or set(by_id) != {n["id"] for n in nodes}:
        raise ValueError("incomplete Cargo graph")
    refs = {p["id"]: f"{p['name']}@{p['version']}#{hashlib.sha256((p.get('source') or 'workspace').encode()).hexdigest()[:16]}" for p in packages}
    if len(set(refs.values())) != len(refs):
        raise ValueError("ambiguous package identifiers")
    members = set(metadata.get("workspace_members") or ())
    components, dependencies, blocked = [], [], []
    for p in packages:
        source = p.get("source")
        ref = refs[p["id"]]
        if disallowed(p["name"], source, p["id"] in members):
            blocked.append(ref)
        component = {"type": "library", "bom-ref": ref, "name": p["name"], "version": p["version"]}
        if source == CRATES_IO:
            component["purl"] = f"pkg:cargo/{p['name']}@{p['version']}"
        components.append(component)
    for n in nodes:
        dependencies.append({"ref": refs[n["id"]], "dependsOn": sorted({refs[d] for d in n["dependencies"]})})
    return {"bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1,
            "components": sorted(components, key=lambda c: c["bom-ref"]),
            "dependencies": sorted(dependencies, key=lambda d: d["ref"])}, sorted(blocked)

def locked_blocked(lock):
    return sorted({f"{p['name']}@{p['version']}" for p in lock["package"]
                   if disallowed(p["name"], p.get("source"), p["name"] in VENDORED
                                 or p["name"] == "live-match-collector")})

def main():
    out = Path(sys.argv[1])
    verify = "--verify" in sys.argv[2:]
    out.mkdir(parents=True, exist_ok=True)
    command = ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"]
    if "--offline" in sys.argv[2:]:
        command.append("--offline")
    lock = digest("Cargo.lock")
    source = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    blocked = locked_blocked(tomllib.loads(Path("Cargo.lock").read_text()))
    try:
        data = json.loads(subprocess.check_output(command))
        sbom, graph_blocked = inventory(data)
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
        if verify:
            return 1
        (out / "dependency-gate.json").write_text(json.dumps({"source": source, "lock_sha256": lock,
            "blocked": blocked, "exit_code": 1, "status": "metadata unavailable or invalid"}, indent=2) + "\n")
        return 1
    blocked = sorted(set(graph_blocked) | set(blocked))
    sbom_bytes = (json.dumps(sbom, indent=2) + "\n").encode("utf-8")
    evidence = {"source": source,
                "lock_sha256": lock, "sbom_sha256": hashlib.sha256(sbom_bytes).hexdigest(),
                "blocked": blocked, "exit_code": int(bool(blocked))}
    if verify:
        try:
            return int(bool(blocked)
                       or (out / "cargo-sbom.cdx.json").read_bytes() != sbom_bytes
                       or json.loads((out / "dependency-gate.json").read_text()) != evidence)
        except (OSError, ValueError):
            return 1
    (out / "cargo-sbom.cdx.json").write_bytes(sbom_bytes)
    (out / "dependency-gate.json").write_text(json.dumps(evidence, indent=2) + "\n")
    return evidence["exit_code"]

if __name__ == "__main__":
    sys.exit(main())