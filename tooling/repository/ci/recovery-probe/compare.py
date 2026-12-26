"""Build the same recovery test with one tracing patch on two pinned commits."""
import hashlib
import json
import os
import platform
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[4]
INSTRUMENTED_FILES = (
    "src/session_goal.rs",
    "src/session_goal/journal_form/tests.rs",
    "src/session_goal/owner_correction/marker.rs",
    "src/session_goal/recovery_diagnostic.rs",
)
SOURCES = {
    "baseline": "627cf4087fc965710b3021db745e4c40a2dc9e01",
    "candidate": "b6710a5f7ebde6a2826e8d1a54c6d9855f8f4c18",
}
TEST = (
    "session_goal::journal_form::tests::"
    "recovery_reads_a_complete_journal_past_the_former_16_mib_bound"
)


def run(command, cwd=ROOT, **options):
    return subprocess.run(command, cwd=cwd, check=True, **options)


def output(*command, cwd=ROOT):
    return run(command, cwd, stdout=subprocess.PIPE, text=True).stdout.strip()


def sha256(path):
    with path.open("rb") as stream:
        digest = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
        return digest.hexdigest()


def build(label, commit, patch, temp, evidence):
    source = temp / f"source-{label}"
    run(["git", "worktree", "add", "--detach", source, commit])
    if output("git", "rev-parse", "HEAD", cwd=source) != commit:
        raise ValueError(f"Wrong source for {label}")
    run(["git", "apply", "--index", patch], source)
    if output("git", "diff", "--cached", "--binary", cwd=source) != patch.read_text().strip():
        raise ValueError(f"Patch differs on {label}")
    env = dict(os.environ, CARGO_TARGET_DIR=str(temp / "cargo-target"))
    command = [
        "cargo", "+1.75.0", "test", "--locked", "--features", "repository-checks",
        "--bin", "exitbind", "--no-run", "--message-format=json",
    ]
    with (evidence / f"build-{label}.jsonl").open("w") as stdout:
        run(command, source, env=env, stdout=stdout)
    messages = map(json.loads, (evidence / f"build-{label}.jsonl").read_text().splitlines())
    executables = [
        entry["executable"] for entry in messages
        if entry["reason"] == "compiler-artifact" and entry.get("executable")
        and entry["target"]["name"] == "exitbind" and entry["profile"]["test"]
    ]
    if len(executables) != 1:
        raise ValueError(f"Expected exactly one test harness for {label}")
    harness = Path(executables[0])
    selected = temp / f"harness-{label}"
    selected.write_bytes(harness.read_bytes())
    selected.chmod(0o700)
    return selected


def main():
    if platform.system() != "Darwin" or platform.machine() != "x86_64":
        raise ValueError("This comparison requires a native Intel macOS host")
    temp = Path(os.environ["RUNNER_TEMP"])
    evidence = temp / "intel-recovery-evidence"
    evidence.mkdir()
    patch = evidence / "instrumentation.patch"
    with patch.open("wb") as stream:
        run(["git", "diff", "--binary", SOURCES["candidate"], "HEAD", "--", *INSTRUMENTED_FILES],
            stdout=stream)
    if not patch.stat().st_size:
        raise ValueError("The checked-out diagnostic commit lacks its instrumentation")
    fixtures = temp / "intel-recovery-fixtures"
    fixtures.mkdir()
    rustc = output("rustc", "+1.75.0", "-vV")
    if "host: x86_64-apple-darwin" not in rustc:
        raise ValueError("The pinned compiler does not target native Intel macOS")
    metadata = {
        "os": output("sw_vers"),
        "image": os.environ["ImageOS"],
        "image_version": os.environ["ImageVersion"],
        "cpu": output("sysctl", "-n", "machdep.cpu.brand_string"),
        "logical_cpus": output("sysctl", "-n", "hw.logicalcpu"),
        "rustc": rustc,
        "cargo": output("cargo", "+1.75.0", "-V"),
        "cargo_environment": {
            key: os.environ.get(key) for key in (
                "CARGO_PROFILE_TEST_OPT_LEVEL", "CARGO_PROFILE_TEST_DEBUG",
                "CARGO_PROFILE_DEV_OPT_LEVEL", "CARGO_PROFILE_DEV_DEBUG",
                "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "RUSTFLAGS",
            )
        },
        "source": SOURCES,
        "workflow_commit": output("git", "rev-parse", "HEAD"),
        "patch_sha256": sha256(patch),
        "isolated_test": TEST,
    }
    (evidence / "metadata.json").write_text(json.dumps(metadata, indent=2) + "\n")
    print(json.dumps(metadata, indent=2), flush=True)
    test_binaries = {
        label: build(label, commit, patch, temp, evidence)
        for label, commit in SOURCES.items()
    }
    metadata["test_harness_sha256"] = {
        label: sha256(binary) for label, binary in test_binaries.items()
    }
    (evidence / "metadata.json").write_text(json.dumps(metadata, indent=2) + "\n")

    test_env = dict(os.environ, TMPDIR=str(fixtures), EXITBIND_RECOVERY_STAGE_PROBE="1")
    order = ("baseline", "candidate", "candidate", "baseline") * 2
    outcomes = []
    for sequence, label in enumerate(order, 1):
        command = [
            test_binaries[label], TEST, "--exact", "--ignored", "--show-output",
            "--test-threads=1",
        ]
        result = subprocess.run(
            command, cwd=temp / f"source-{label}", env=test_env,
            text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False,
        )
        output_file = evidence / f"sample-{sequence:02d}-{label}.log"
        output_file.write_text(result.stdout)
        outcomes.append({"sample": sequence, "subject": label, "exit": result.returncode})
        print(f"Sample {sequence} ({label}) exit={result.returncode}\n{result.stdout}", flush=True)
    (evidence / "outcomes.json").write_text(json.dumps(outcomes, indent=2) + "\n")

    for outcome in outcomes:
        sequence, label = outcome["sample"], outcome["subject"]
        text = (evidence / f"sample-{sequence:02d}-{label}.log").read_text()
        expected = ("call=first", "recovery_owner_probe protocol=1", "recovery_owner_probe protocol=2")
        if "running 1 test" not in text or any(text.count(marker) != 1 for marker in expected):
            raise ValueError(f"Sample {sequence} lacks complete test observations")
        if outcome["exit"] not in (0, 101):
            raise ValueError(f"Sample {sequence} exited outside libtest")
        if outcome["exit"] == 101 and "exceeded its 750 ms cooperative budget" not in text:
            raise ValueError(f"Sample {sequence} failed for a non-budget reason")


if __name__ == "__main__":
    main()
