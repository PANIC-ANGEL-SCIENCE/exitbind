"""Exercise storage questions with distinct reader obligations."""

import json
import subprocess
import tempfile
import unittest
from pathlib import Path


SCANNER = Path(__file__).resolve().parents[1] / "tooling/repository/checks/affected_rust_tests.py"

WRITER = '''fn write_companion() {
    fs::write(".exitbind/runs/work.companion", b"changed").unwrap();
}
'''
PATCH = '''--- a/src/storage.rs
+++ b/src/storage.rs
@@ -1,0 +1,3 @@
+fn write_companion() {
+    fs::write(".exitbind/runs/work.companion", b"changed").unwrap();
+}
'''
READERS = '''
fn select_file() -> PathBuf {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap().path();
    selected
}

fn all_bytes() -> Vec<Vec<u8>> {
    let entries = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    entries
}

fn middle() -> Vec<Vec<u8>> { all_bytes() }
fn renamed() -> Vec<Vec<u8>> { middle() }

fn ledger_snapshot_decoy() -> usize { 42 }

#[test]
fn selection() {
    let chosen = select_file();
    assert!(chosen.is_some());
}

#[test]
fn unchanged_bytes() {
    let before = renamed();
    assert_eq!(before, renamed());
}

#[test]
fn both_obligations() {
    let chosen = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap().path();
    let before = fs::read(&chosen).unwrap();
    assert_eq!(fs::read(&chosen).unwrap(), before);
}

#[test]
fn caller_to_change() {
    let before = all_bytes();
    assert_eq!(before.len(), 1);
}

#[test]
fn unrelated_decoy() {
    assert_eq!(ledger_snapshot_decoy(), 42);
}
'''


class StorageQuestions(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        (self.root / "src").mkdir()
        (self.root / "tests").mkdir()
        (self.root / "Cargo.toml").write_text(
            '[package]\nname = "fixture"\nversion = "0.1.0"\n'
            'autotests = false\nautobins = false\n'
            '[[test]]\nname = "readers"\npath = "tests/readers.rs"\n'
        )
        (self.root / "src/storage.rs").write_text(WRITER)
        (self.root / "tests/readers.rs").write_text(READERS)
        self.patch = self.root / "change.patch"
        self.patch.write_text(PATCH)

    def tearDown(self):
        self.temp.cleanup()

    def scan(self, *args):
        return subprocess.run(
            ["python3", "-B", str(SCANNER), "--root", str(self.root),
             "--patch", str(self.patch), *args],
            check=True, capture_output=True, text=True,
        ).stdout

    def test_group_and_indirect_reader_keep_obligations(self):
        short = self.scan()
        full = self.scan("--full")
        data = json.loads(self.scan("--full", "--json"))
        self.assertIn("Shared storage question for .exitbind/runs", short)
        self.assertIn("exact directory layout fixed", short)
        self.assertIn("companion/neighbor bytes", short)
        self.assertIn("Both selection and byte comparison", short)
        self.assertIn("unchanged_bytes", full)
        self.assertIn("middle -> all_bytes", full)
        self.assertIn("byte comparison; reader tests/readers.rs", full)
        self.assertIn("byte comparison, selection", full)
        self.assertNotIn("unrelated_decoy", full)
        names = [candidate["test"] for candidate in data["candidates"]]
        self.assertEqual(len(names), len(set(names)))
        self.assertIn("both_obligations", names)
        self.assertNotIn("unrelated_decoy", names)

    def test_changed_assertion_revises_only_its_advisory_obligation(self):
        before = self.scan("--full")
        source = (self.root / "tests/readers.rs").read_text()
        (self.root / "tests/readers.rs").write_text(
            source.replace("assert_eq!(before.len(), 1);", "assert_eq!(before, all_bytes());")
        )
        after = self.scan("--full")

        def row(text, name):
            lines = text.splitlines()
            start = next(i for i, line in enumerate(lines) if line.startswith("readers " + name + " "))
            end = next((i for i in range(start + 1, len(lines)) if not lines[i].startswith("  ")), len(lines))
            return "\n".join(lines[start:end])

        self.assertIn("entry count or presence", row(before, "caller_to_change"))
        self.assertIn("byte comparison", row(after, "caller_to_change"))
        self.assertNotIn("entry count or presence", row(after, "caller_to_change"))
        for name in ("selection", "unchanged_bytes", "both_obligations"):
            self.assertEqual(row(before, name), row(after, name))

    def test_single_reader_proceeds_without_shared_question(self):
        (self.root / "tests/readers.rs").write_text('''
fn single() {
    let selected = fs::read_dir(".exitbind/runs").unwrap().find(|e| e.is_ok());
    assert!(selected.is_some());
}
#[test]
fn only_reader() { single(); }
''')
        short = self.scan()
        self.assertIn("only_reader", short)
        self.assertNotIn("Shared storage question", short)

    def test_many_directories_are_bounded_and_reconciled_in_full(self):
        writer_lines = []
        reader_lines = []
        for index in range(3):
            directory = f"store{index}/runs"
            writer_lines.append(f'    fs::write("{directory}/companion", b"x").unwrap();')
            reader_lines.append(f'''
fn snapshot{index}() -> Vec<Vec<u8>> {{
    let entries = fs::read_dir("{directory}").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    entries
}}
#[test]
fn count{index}() {{ assert_eq!(snapshot{index}().len(), 1); }}
#[test]
fn compare{index}() {{ let before = snapshot{index}(); assert_eq!(before, snapshot{index}()); }}
''')
        writer = "fn write_all() {\n" + "\n".join(writer_lines) + "\n}\n"
        (self.root / "src/storage.rs").write_text(writer)
        (self.root / "tests/readers.rs").write_text("\n".join(reader_lines))
        self.patch.write_text("--- a/src/storage.rs\n+++ b/src/storage.rs\n@@ -1,0 +1,5 @@\n" +
                              "".join("+" + line + "\n" for line in writer.splitlines()))
        short = self.scan()
        full = self.scan("--full")
        self.assertEqual(short.count("Shared storage question for"), 2)
        self.assertIn("1 more shared directories", short)
        self.assertIn("6 unique candidates in shared directories; 0 outside them", full)
        for index in range(3):
            self.assertIn(f"store{index}/runs: 2 unique candidate tests", full)
            self.assertEqual(full.count(f"Possible obligations for store{index}/runs"), 2)

    def test_unrelated_file_comparison_does_not_become_a_byte_snapshot(self):
        (self.root / "tests/readers.rs").write_text('''
#[test]
fn parse_and_compare_other_file() {
    let unrelated = fs::read("other").unwrap();
    let ledger = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    let parsed = from_slice(ledger);
    assert_eq!(parsed, "expected");
    assert_eq!(unrelated, fs::read("other").unwrap());
}
''')
        full = self.scan("--full")
        self.assertIn("parsing", full)
        self.assertNotIn("byte comparison", full)

    def test_unrelated_byte_read_does_not_turn_path_comparison_into_snapshot(self):
        (self.root / "tests/readers.rs").write_text('''
#[test]
fn compare_names_and_read_other_file() {
    let unrelated = fs::read("other/place").unwrap();
    let before = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| entry.unwrap().file_name()).collect();
    let after = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(before, after);
    assert!(!unrelated.is_empty());
}
#[test]
fn count_entries() {
    let entries = fs::read_dir(".exitbind/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
''')
        short = self.scan()
        full = self.scan("--full")
        self.assertIn("Possible obligations for .exitbind/runs: state comparison", full)
        self.assertNotIn("byte comparison", full)
        self.assertNotIn("Possible byte comparison", short)

        (self.root / "tests/readers.rs").write_text('''
fn all_bytes() -> Vec<Vec<u8>> {
    let entries = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    entries
}
#[test]
fn compare_counts() {
    let before = all_bytes();
    let after = all_bytes();
    assert_eq!(before.len(), after.len());
}
''')
        full = self.scan("--full")
        self.assertIn("Possible obligations for .exitbind/runs: state comparison", full)
        self.assertNotIn("byte comparison", full)

    def test_post_read_length_projection_stays_a_generic_comparison(self):
        (self.root / "tests/readers.rs").write_text('''
#[test]
fn compare_lengths() {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap().path();
    let before_len = fs::read(&selected).unwrap().len();
    let after_len = fs::read(&selected).unwrap().len();
    assert_eq!(before_len, after_len);
}
fn selected_length() -> usize {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap();
    fs::read(selected.path()).unwrap().len()
}
#[test]
fn compare_helper_lengths() {
    let before = selected_length();
    let after = selected_length();
    assert_eq!(before, after);
}
#[test]
fn compare_raw_bytes() {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap();
    let before = fs::read(selected.path()).unwrap();
    let after = fs::read(selected.path()).unwrap();
    assert_eq!(before, after);
}
#[test]
fn compare_direct_reads() {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap();
    assert_eq!(fs::read(selected.path()).unwrap(), fs::read(selected.path()).unwrap());
}
fn selected_bytes() -> Vec<u8> {
    let selected = fs::read_dir(".exitbind/runs").unwrap()
        .find(|entry| entry.as_ref().unwrap().path().is_file()).unwrap().unwrap();
    fs::read(selected.path()).unwrap()
}
#[test]
fn compare_helper_bytes() {
    let before = selected_bytes();
    let after = selected_bytes();
    assert_eq!(before, after);
}
fn all_files() -> Vec<(PathBuf, Vec<u8>)> {
    let entries = fs::read_dir(".exitbind/runs").unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        }).collect();
    entries
}
#[test]
fn compare_all_files() {
    let before = all_files();
    let after = all_files();
    assert_eq!(before, after);
}
''')
        short = self.scan()
        full = self.scan("--full")

        def row(name):
            lines = full.splitlines()
            start = next(i for i, line in enumerate(lines) if line.startswith("readers " + name + " "))
            end = next((i for i in range(start + 1, len(lines)) if not lines[i].startswith("  ")), len(lines))
            return "\n".join(lines[start:end])

        for name in ("compare_lengths", "compare_helper_lengths"):
            self.assertIn("state comparison", row(name))
            self.assertNotIn("byte comparison", row(name))
        for name in ("compare_raw_bytes", "compare_direct_reads"):
            self.assertIn("byte comparison, selection", row(name))
        for name in ("compare_helper_bytes", "compare_all_files"):
            self.assertIn("byte comparison", row(name))
        both_line = next(line for line in short.splitlines() if "Both selection and byte comparison" in line)
        self.assertTrue(any(name in both_line for name in ("compare_raw_bytes", "compare_direct_reads")))

    def test_cfg_rows_keep_their_evidence_and_count_selectors(self):
        writer = '''fn write_neighbors() {
    std::fs::write("alpha/runs/neighbor", b"x").unwrap();
    std::fs::write("beta/runs/neighbor", b"x").unwrap();
}
'''
        (self.root / "src/storage.rs").write_text(writer)
        self.patch.write_text("--- a/src/storage.rs\n+++ b/src/storage.rs\n@@ -1,0 +1,4 @@\n" +
                              "".join("+" + line + "\n" for line in writer.splitlines()))
        variants = [
            '''#[cfg(unix)]
#[test]
fn shared_name() {
    let entries = std::fs::read_dir("alpha/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
''',
            '''#[cfg(windows)]
#[test]
fn shared_name() {
    let entries = std::fs::read_dir("beta/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
''',
        ]
        distinct = '''#[test]
fn alpha_only() {
    let entries = std::fs::read_dir("alpha/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
#[test]
fn beta_only() {
    let entries = std::fs::read_dir("beta/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
'''
        for ordered in (variants, list(reversed(variants))):
            source = "".join(ordered) + distinct
            (self.root / "tests/readers.rs").write_text(source)
            short = self.scan()
            full = self.scan("--full")
            data = json.loads(self.scan("--full", "--json"))
            self.assertEqual(data["total_candidates"], 4)
            self.assertIn("Shared questions cover 3 unique candidates; 0 remain", short)
            self.assertIn("3 unique candidates in shared directories; 0 outside them", full)
            self.assertIn("3/3 candidates shown", short)
            self.assertIn("3/3 candidates shown", full)
            for directory in ("alpha/runs", "beta/runs"):
                self.assertIn(f"Shared storage question for {directory} (2 candidate tests)", short)
                self.assertIn(f"{directory}: 2 unique candidate tests", full)
            lines = source.splitlines()
            for row in (item for item in data["candidates"] if item["test"] == "shared_name"):
                line = row["line"]
                directory = "alpha/runs" if "alpha/runs" in lines[line] else "beta/runs"
                marker = f"readers shared_name (tests/readers.rs:{line}, features: none)"
                section = full.split(marker, 1)[1].split("\nreaders ", 1)[0]
                self.assertIn(f"Possible obligations for {directory}", section)
                other = "beta/runs" if directory == "alpha/runs" else "alpha/runs"
                self.assertNotIn(f"Possible obligations for {other}", section)

        (self.root / "tests/readers.rs").write_text("".join(variants))
        self.assertNotIn("Shared storage question", self.scan())

        feature_variants = ("".join(variants) + distinct).replace(
            "#[cfg(unix)]", '#[cfg(feature = "a")]'
        ).replace("#[cfg(windows)]", '#[cfg(feature = "b")]')
        (self.root / "tests/readers.rs").write_text(feature_variants)
        self.assertIn("4/4 candidates shown", self.scan("--full"))

    def test_distinct_read_directories_keep_their_membership_uncertain(self):
        writer = '''fn write_neighbors() {
    std::fs::write("alpha/runs/neighbor", b"x").unwrap();
    std::fs::write("beta/runs/neighbor", b"x").unwrap();
}
'''
        (self.root / "src/storage.rs").write_text(writer)
        self.patch.write_text("--- a/src/storage.rs\n+++ b/src/storage.rs\n@@ -1,0 +1,4 @@\n" +
                              "".join("+" + line + "\n" for line in writer.splitlines()))
        (self.root / "tests/readers.rs").write_text('''
#[test]
fn dual_reader() {
    let alpha_entries = fs::read_dir("alpha/runs").unwrap();
    let selected = alpha_entries.filter_map(Result::ok).find(|entry| entry.path().is_file());
    assert!(selected.is_some());
    let beta_before = fs::read_dir("beta/runs").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    let beta_after = fs::read_dir("beta/runs").unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap()).collect();
    assert_eq!(beta_before, beta_after);
}
#[test]
fn alpha_count() {
    let entries = fs::read_dir("alpha/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
#[test]
fn beta_count() {
    let entries = fs::read_dir("beta/runs").unwrap();
    assert_eq!(entries.count(), 1);
}
''')
        short = self.scan()
        full = self.scan("--full")
        self.assertIn("Shared questions cover 3 unique candidates; 0 remain", short)
        self.assertEqual(short.count("Possible reader intent unclear"), 2)
        self.assertNotIn("Both selection and byte comparison", short)
        section = full.split("readers dual_reader (", 1)[1].split("\nreaders ", 1)[0]
        for directory in ("alpha/runs", "beta/runs"):
            self.assertIn(f"Possible obligations for {directory}: reader intent unclear", section)
        self.assertNotIn("byte comparison", section)
        self.assertNotIn("selection", section.split("Possible obligations for ", 1)[1])


if __name__ == "__main__":
    unittest.main()
