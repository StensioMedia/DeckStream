#!/usr/bin/env python3
"""Check real manifests and exercise the architecture guard on isolated fixtures.

Python >= 3.11; only the standard library. Run with -B to avoid bytecode files.
Fixture writes and cleanup are confined to ROOT/target/architecture-tests.
"""
from __future__ import annotations

import argparse
import sys
import tempfile
import unittest
from pathlib import Path

if sys.version_info < (3, 11):
    raise SystemExit("Architecture checks require Python 3.11 or newer (stdlib tomllib).")

from architecture_contracts import LAYERS, check, core_io_errors


class ArchitectureFixtures(unittest.TestCase):
    base: Path

    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="contract-", dir=self.base)
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name).resolve()
        self.assertTrue(self.directory.is_relative_to(self.base.resolve()))
        self.root = self.directory / "workspace"
        self.root.mkdir()
        self.write("Cargo.toml", '''[workspace]
members = ["crates/core", "crates/adapters", "crates/server", "crates/app"]
[workspace.dependencies]
serde = "1"
''')
        for folder, name in (("core", "deckstream-core"), ("adapters", "deckstream-adapters"),
                             ("server", "deckstream-server"), ("app", "deckstream")):
            dependency = 'serde.workspace = true\n' if folder == "core" else ''
            for target in sorted(LAYERS[name]):
                leaf = "app" if target == "deckstream" else target.removeprefix("deckstream-")
                dependency += f'{target} = {{ path = "../{leaf}" }}\n'
            self.write(f"crates/{folder}/Cargo.toml",
                       f'[package]\nname = "{name}"\nversion = "0.0.0"\n[dependencies]\n{dependency}')
            self.write(f"crates/{folder}/src/lib.rs", "// Isolated architecture fixture.\n")

    def write(self, relative: str, text: str):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def append(self, relative: str, text: str):
        path = self.root / relative
        path.write_text(path.read_text(encoding="utf-8") + text, encoding="utf-8")

    def errors(self):
        return "\n".join(check(self.root)[1])

    def test_approved_graph_and_inherited_alias_resolve_workspace_paths(self):
        manifest = self.root / "crates/adapters/Cargo.toml"
        manifest.write_text(manifest.read_text().replace(
            'deckstream-core = { path = "../core" }', 'domain.workspace = true'), encoding="utf-8")
        self.append("Cargo.toml", 'domain = { path = "crates/core", package = "deckstream-core" }\n')
        self.assertEqual(self.errors(), "")

    def test_core_cannot_depend_on_outer_layer_even_via_alias(self):
        self.append("crates/core/Cargo.toml", 'outer = { path = "../app", package = "deckstream" }\n')
        errors = self.errors()
        self.assertIn("forbidden layer edge deckstream-core -> deckstream", errors)
        self.assertIn("Dependency cycle:", errors)

    def test_adapters_cannot_depend_on_server(self):
        self.append("crates/adapters/Cargo.toml", 'deckstream-server = { path = "../server" }\n')
        self.assertIn("forbidden layer edge deckstream-adapters -> deckstream-server", self.errors())

    def test_target_dev_and_build_dependencies_obey_the_same_contract(self):
        for section in ("dev-dependencies", "build-dependencies", "target.'cfg(windows)'.dependencies"):
            with self.subTest(section=section):
                manifest = self.root / "crates/core/Cargo.toml"
                before = manifest.read_text(encoding="utf-8")
                self.append("crates/core/Cargo.toml", f'\n[{section}]\nnetwork = {{ package = "reqwest", version = "0.13" }}\n')
                self.assertIn("external core dependency 'reqwest' is not approved", self.errors())
                manifest.write_text(before, encoding="utf-8")

    def test_workspace_inheritance_cannot_hide_a_forbidden_local_edge(self):
        self.append("Cargo.toml", 'outer = { path = "crates/app", package = "deckstream" }\n')
        self.append("crates/server/Cargo.toml", 'outer.workspace = true\n')
        self.assertIn("forbidden layer edge deckstream-server -> deckstream", self.errors())

    def test_unapproved_local_package_and_local_patch_are_detected(self):
        self.append("crates/app/Cargo.toml", 'extra = { path = "../../../outside" }\n')
        self.assertIn("unapproved local dependency", self.errors())
        self.append("Cargo.toml", '\n[patch.crates-io]\nserde = { path = "crates/server" }\n')
        self.assertIn("Local Cargo override", self.errors())
        self.append("Cargo.toml", '\n[package]\nname = "unapproved-root-package"\nversion = "0.0.0"\n')
        self.assertIn("four distinct approved layers", self.errors())

    def test_core_build_script_cannot_move_io_out_of_src(self):
        self.write("crates/core/build.rs", "fn main() {}\n")
        self.assertIn("build scripts are outside the pure-core contract", self.errors())

    def test_core_source_files_are_checked_as_part_of_the_repository_contract(self):
        self.write("crates/core/src/lib.rs", 'use std::fs::read as fetch; fn f() { fetch("x"); }')
        errors = self.errors()
        self.assertIn("lib.rs:1: concrete core I/O call std::fs::read", errors)

    def test_concrete_io_detects_direct_grouped_imported_and_aliased_calls(self):
        for source in (
            'fn f() { ::std::fs::read("x"); }',
            'use std::{fs::{File as Data, read as load}}; fn f() { Data::open("x"); }',
            'use std::fs as disk; fn f() { disk::read::<&str>("x"); }',
            'use std::fs as disk; use disk::read as fetch; fn f() { fetch("x"); }',
            'use std::env::var as setting; fn f() { setting("HOME"); }',
            'fn f() { println!("hello"); }',
        ):
            with self.subTest(source=source):
                self.assertTrue(core_io_errors(Path("fixture.rs"), source))

    def test_ports_types_comments_literals_and_compile_time_assets_are_allowed(self):
        source = '''use std::{io, time::Duration};
fn port() -> io::Result<Duration> { Err(io::Error::other("std::fs::read(1)")) }
// std::process::Command::new("x");
/* outer /* nested */ std::env::var("x"); */
const EXAMPLE: &str = r###"use std::fs; fs::read("x");"###;
const BYTES: &[u8] = br##"quotes " std::fs::read("x");"##;
const CHAR: char = '"';
const ASSET: &str = include_str!("schema.json");
fn pure() { std::net::Ipv4Addr::new(127, 0, 0, 1); std::env::join_paths(["a", "b"]); }
'''
        self.assertEqual(core_io_errors(Path("fixture.rs"), source), [])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    arguments = parser.parse_args()
    root = arguments.root.resolve()
    ArchitectureFixtures.base = root / "target/architecture-tests"
    ArchitectureFixtures.base.mkdir(parents=True, exist_ok=True)
    tests = unittest.defaultTestLoader.loadTestsFromTestCase(ArchitectureFixtures)
    result = unittest.TextTestRunner(verbosity=2).run(tests)
    try:
        graph, errors = check(root)
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Architecture check could not read the Cargo graph: {error}", file=sys.stderr)
        return 1
    for name, targets in sorted(graph.items()):
        print(f"{name} -> {', '.join(sorted(targets)) or '(no local dependencies)'}")
    for error in errors:
        print(error, file=sys.stderr)
    if errors or not result.wasSuccessful():
        return 1
    print("Architecture contracts passed for the repository and isolated negative fixtures.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
