"""Run the SQLite ABI probe against a local Native Shell checkout on Apple silicon."""

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from string import Template


TESTS = Path(__file__).resolve().parent


def package(checkout, work):
    probe = work / "probe"
    shutil.copytree(TESTS / "src", probe / "src")
    shutil.copy(TESTS / "nsh.json", probe)
    manifest = Template((TESTS / "Cargo.toml.in").read_text()).substitute(
        core=json.dumps(str(checkout / "crates/nsh-core")),
        module=json.dumps(str(TESTS.parents[1])),
    )
    (probe / "Cargo.toml").write_text(manifest)
    subprocess.run([checkout / "target/debug/nsh", "package", "--target", "macos"], cwd=probe, check=True)
    return probe / "prebuilt/macos"


def link(library, metadata, work):
    module, = metadata["description"]["sets"]
    if metadata["name"] != "sqlite-probe" or module["specifier"] != "sqlite-probe":
        raise ValueError("Unexpected prebuilt module identity")
    exports = [item["name"] for item in module["exports"]]
    if exports != ["roundTrip"]:
        raise ValueError(f"Unexpected prebuilt exports: {exports}")
    dylib = work / "sqlite-probe.dylib"
    subprocess.run(
        ["xcrun", "clang", "-dynamiclib", "--target=arm64-apple-macos13.0", "-o", dylib, library / "library.o"],
        cwd=work,
        check=True,
    )
    return {
        "name": metadata["name"],
        "entry": "nsh_nshm_" + metadata["name"],
        "path": str(dylib),
        "specifier": module["specifier"],
        "exports": exports,
    }


def run_host(checkout, work, library):
    host = work / "host"
    host.mkdir()
    shutil.copy(TESTS / "host.rs", host / "main.rs")
    shutil.copy(TESTS / "Probe.tsx", host)
    shutil.copy(checkout / "Cargo.lock", host)
    crates = checkout / "crates"
    manifest = f'''[package]
name = "sqlite-probe-host"
version = "0.1.0"
edition = "2024"

[[bin]]
name = "probe"
path = "main.rs"

[dependencies]
nsh-dev = {{ path = {json.dumps(str(crates / 'nsh-dev'))}, features = ["prebuilt"] }}
nsh-testing = {{ path = {json.dumps(str(crates / 'nsh-testing'))}, features = ["bundle"] }}
'''
    (host / "Cargo.toml").write_text(manifest)
    subprocess.run(["cargo", "run", "--", json.dumps([library]), host / "Probe.tsx"], cwd=host, check=True)


def main(checkout):
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory).resolve()
        library = package(checkout, work)
        metadata = json.loads((library / "library.json").read_text())
        run_host(checkout, work, link(library, metadata, work))
        size = (library / "library.o").stat().st_size
        print(f"SQLite passed on two engines (ABI {metadata['abi']}, {size} bytes)")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python3 tests/prebuilt/run.py PATH_TO_NSH_CHECKOUT")
    main(Path(sys.argv[1]).resolve())
