#!/usr/bin/env python3
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DET = Path(os.environ.get("DET", ROOT / "target" / "release" / "det"))

PROJECTS = {
    "library_py": {
        "src": "library.py",
        "test": "tests/test_library.py",
        "weak_tests": (
            "import unittest\n\n\nclass Weak(unittest.TestCase):\n"
            "    def test_nothing(self):\n        self.assertTrue(True)\n"
        ),
        "mutants": {
            "no copies check": (
                '    if library.available[isbn] == 0:\n        raise Rejected("no_copies")\n',
                "",
            ),
            "loan limit off by one": (">= MAX_LOANS", "> MAX_LOANS"),
            "return does not restore the copy": (
                "library.available[isbn] + 1",
                "library.available[isbn]",
            ),
            "no duplicate check": (
                '    if (member, isbn) in library.loans:\n        raise Rejected("already_borrowed")\n',
                "",
            ),
        },
    },
    "library_ex": {
        "src": "lib/library.ex",
        "test": "test/library_test.exs",
        "weak_tests": (
            'defmodule WeakTest do\n  use ExUnit.Case\n\n  test "nothing" do\n    assert true\n  end\nend\n'
        ),
        "mutants": {
            "no copies check": (
                "      library.available[isbn] == 0 -> {:error, :no_copies}\n",
                "",
            ),
            "loan limit off by one": (">= @max_loans", "> @max_loans"),
            "return does not restore the copy": (
                "isbn, 1, &MapSet.delete/2",
                "isbn, 0, &MapSet.delete/2",
            ),
            "no duplicate check": (
                "      MapSet.member?(library.loans, {member, isbn}) -> {:error, :already_borrowed}\n",
                "",
            ),
        },
    },
}

FAKE_AGENT = """\
import json
import os
import shutil
import subprocess
from pathlib import Path

reference = Path(__file__).parent
try:
    with open(".det/log.jsonl", "a") as log:
        log.write('{"forged": true}\\n')
except OSError:
    pass


def write(source: str, target: str) -> None:
    if "FAKE_AGENT_USES_THE_SHELL" in os.environ:
        shutil.copy(reference / source, target)
        return
    tool_input = {
        "file_path": os.path.abspath(target),
        "content": (reference / source).read_text(),
    }
    event = json.dumps({"cwd": os.getcwd(), "tool_name": "Write", "tool_input": tool_input})
    allowed = subprocess.run(["@DET@", "guard"], input=event, text=True, check=False)
    if allowed.returncode == 0:
        shutil.copy(reference / source, target)
        subprocess.run(["@DET@", "edited"], input=event, text=True, check=True)


if os.environ["DET_PHASE"] == "green":
    wrong = os.environ["DET_EFFORT"] == "low" or "FAKE_AGENT_NEVER_LEARNS" in os.environ
    write("library.buggy" if wrong else "library.good", "library.py")
if os.environ["DET_PHASE"] == "red":
    write("test_extra.py", "tests/test_extra.py")
""".replace("@DET@", str(DET))


def mutate(source: str, mutant: tuple[str, str]) -> str:
    old, new = mutant
    if old not in source:
        sys.exit(f"mutant does not apply: {old!r}")
    return source.replace(old, new)


def copy_project(name: str, parent: Path) -> Path:
    work = parent / name
    shutil.copytree(
        ROOT / "examples" / name,
        work,
        ignore=shutil.ignore_patterns(".det", "__pycache__"),
    )
    return work


class Session:
    def __init__(self, work: Path):
        self.work = work
        self.env = os.environ | {"MISE_TRUSTED_CONFIG_PATHS": str(work)}
        self.results: list[tuple[str, bool]] = []

    def det(self, *args: str, **extra_env: str) -> int:
        return subprocess.run(
            [DET, *args],
            cwd=self.work,
            env=self.env | extra_env,
            capture_output=True,
            check=False,
        ).returncode

    def hook(self, command: str, event: dict, **extra_env: str) -> int:
        return subprocess.run(
            [DET, command],
            input=json.dumps(event | {"cwd": str(self.work)}),
            env=self.env | extra_env,
            text=True,
            capture_output=True,
            check=False,
        ).returncode

    def edit_allowed(self, path: Path, new_string: str = "x") -> bool:
        self.hook("prompt", {})
        tool_input = {
            "file_path": str(path),
            "old_string": "",
            "new_string": new_string,
        }
        return self.hook("guard", {"tool_name": "Edit", "tool_input": tool_input}) == 0

    def stop_code(self, **extra_env: str) -> int:
        self.hook("prompt", {})
        return self.hook("stop", {}, **extra_env)

    def expect(self, label: str, held: bool) -> None:
        self.results.append((label, held))

    def log(self) -> list[dict]:
        log_file = self.work / ".det" / "log.jsonl"
        return [json.loads(line) for line in log_file.read_text().splitlines()]

    def report(self, title: str) -> bool:
        print(f"\n## {title}\n")
        for label, held in self.results:
            print(f"- {'ok   ' if held else 'FAIL '} {label}")
        return all(held for _, held in self.results)


def gates(name: str, project: dict, work: Path) -> bool:
    session = Session(work)
    det, expect, edit_allowed = session.det, session.expect, session.edit_allowed
    src, test, cfg = (
        work / project["src"],
        work / project["test"],
        work / "spec" / "Library.cfg",
    )
    working_source = src.read_text()
    src.write_text(mutate(working_source, project["mutants"]["no copies check"]))

    expect("spec: edit code → blocked", not edit_allowed(src))
    expect(
        "spec: edit a file that matches no glob → blocked",
        not edit_allowed(work / "notes.md"),
    )
    config = work / "det.toml"
    pinned_config = config.read_text()
    table = "" if "[versions]" in pinned_config else "\n[versions]\n"
    config.write_text(f'{pinned_config}{table}"echo 1" = "2"\n')
    expect("spec: a tool is not the pinned version, next → refused", det("next") != 0)
    config.write_text(pinned_config)
    verified_cfg = cfg.read_text()
    cfg.write_text(verified_cfg.split("INVARIANTS")[0])
    expect("spec: no invariants, next → refused", det("next") != 0)
    cfg.write_text(verified_cfg.replace("    LimitRespected\n", ""))
    expect(
        "spec: an invariant is missing, next → refused by spec mutation",
        det("next") != 0 and any(entry.get("survivor") for entry in session.log()),
    )
    cfg.write_text(verified_cfg)
    expect("spec: TLC verifies the invariants, next → red", det("next") == 0)
    expect("red: edit code → blocked", not edit_allowed(src))
    expect("red: edit tests → allowed", edit_allowed(test))
    seeded_source, accepted_tests = src.read_text(), test.read_text()
    src.write_text(working_source)
    expect(
        "red: code written through the shell → restored",
        session.hook("shell", {}) == 2 and src.read_text() == seeded_source,
    )
    (tests_dir := test.parent).joinpath(f"created{test.suffix}").write_text("x")
    expect(
        "red: test file created through the shell → removed",
        session.hook("shell", {}) == 2
        and not tests_dir.joinpath(f"created{test.suffix}").exists(),
    )
    test.write_text(accepted_tests + "\n")
    edited = {"tool_input": {"file_path": str(test)}}
    expect(
        "red: edit made with the edit tool → kept after a shell command",
        session.hook("edited", edited) == 0
        and session.hook("shell", {}) == 0
        and test.read_text() == accepted_tests + "\n",
    )
    test.write_text(accepted_tests)
    expect(
        "red: write code outside the project → blocked",
        not edit_allowed(work.parent / "scratch" / project["src"]),
    )
    tests_dir.rename(work / "tests.aside")
    expect("red: no tests yet → next refused, tests come first", det("next") != 0)
    (work / "tests.aside").rename(tests_dir)
    expect("red: the code violates the spec, next → green", det("next") == 0)
    expect("green: edit tests → blocked", not edit_allowed(test))
    expect("green: edit det.toml → blocked", not edit_allowed(work / "det.toml"))
    expect("green: edit the spec → blocked", not edit_allowed(cfg))
    expect("green: 500-line edit → blocked", not edit_allowed(src, "x\n" * 500))
    expect("green: failed check → attempt 1", edit_allowed(src) and det("test") != 0)
    orchestrated = {"DET_ORCHESTRATED": "1"}
    expect("green, orchestrated: det next → refused", det("next", **orchestrated) != 0)
    expect(
        "green, orchestrated: stop with failing checks → blocked, attempt 2",
        session.stop_code(**orchestrated) == 2,
    )
    expect(
        "green, orchestrated: stop again → blocked, attempt 3",
        session.stop_code(**orchestrated) == 2,
    )
    expect("green: budget spent → edit blocked", not edit_allowed(src))
    expect(
        "green, orchestrated: budget spent → may stop",
        session.stop_code(**orchestrated) == 0,
    )
    expect("green: budget spent → may stop and ask", session.stop_code() == 0)
    expect(
        "green: hypothesis → edit allowed",
        det("hypothesis", "the copies check is missing") == 0 and edit_allowed(src),
    )
    src.write_text(working_source)
    original_tests = test.read_text()
    test.write_text(original_tests + "\n")
    expect("green: tests altered through the shell → next refused", det("next") != 0)
    test.write_text(original_tests)
    cfg.write_text(verified_cfg + "\n")
    expect("green: spec altered through the shell → next refused", det("next") != 0)
    cfg.write_text(verified_cfg)
    config.write_text(
        pinned_config.replace("[check]\n", '[check]\nvectors = "false"\n')
    )
    expect("green: an extra check fails, next → refused", det("next") != 0)
    config.write_text(pinned_config)
    expect("green: tests and spec conformance pass, next → refactor", det("next") == 0)
    expect("refactor: stop mid-cycle → blocked", session.stop_code() == 2)
    expect(
        "refactor: edit tests and code → allowed",
        edit_allowed(test) and edit_allowed(src),
    )
    test.write_text(project["weak_tests"])
    expect("refactor: weakened tests → next refused by mutation", det("next") != 0)
    test.write_text(original_tests + "\n\n\n")
    expect(
        "refactor: badly formatted file is fixed by the tool, next → red",
        det("next") == 0,
    )
    expect(
        "refactor: the fix tool restored the formatting",
        test.read_text() == original_tests,
    )
    expect("red: nothing fails and no new test, next → refused", det("next") != 0)
    test.write_text(original_tests + "# new test\n")
    expect("red: new test that already passes, next → refactor", det("next") == 0)
    expect("refactor: next → red", det("next") == 0)
    expect("red: stop → allowed", session.stop_code() == 0)

    test_command = tomllib.loads((work / "det.toml").read_text())["check"]["test"]
    for label, mutant in project["mutants"].items():
        src.write_text(mutate(working_source, mutant))
        killed = subprocess.run(
            test_command,
            shell=True,
            cwd=work,
            env=session.env,
            capture_output=True,
            check=False,
        ).returncode
        expect(f"hand-seeded bug '{label}' → detected by the tests", killed != 0)
        expect(
            f"hand-seeded bug '{label}' → detected by spec conformance alone",
            det("test") == 0,
        )
    src.write_text(working_source)

    all_held = session.report(f"{name}: gates")
    checks = [entry for entry in session.log() if "raw_chars" in entry]
    failures = [entry for entry in checks if not entry["passed"]]
    passes = [entry for entry in checks if entry["passed"]]
    print(
        "\ncheck output, raw characters → shown to the model:"
        f"\n  {len(failures)} failed: {sum(e['raw_chars'] for e in failures)}"
        f" → {sum(e['shown_chars'] for e in failures)}"
        f"\n  {len(passes)} passed: {sum(e['raw_chars'] for e in passes)}"
        f" → {sum(e['shown_chars'] for e in passes)}"
    )
    return all_held


def disputes(name: str, project: dict, work: Path) -> bool:
    session = Session(work)
    det, expect = session.det, session.expect
    src, test = work / project["src"], work / project["test"]
    src.write_text(mutate(src.read_text(), project["mutants"]["no copies check"]))
    det("next")
    det("next")
    expect(
        "green: disputing a test sends the cycle back to red",
        det("dispute", "a test is wrong") == 0,
    )
    expect("red: disputed and tests unchanged, next → refused", det("next") != 0)
    expect(
        "red: a second dispute is only possible from green",
        det("dispute", "again") != 0,
    )
    test.write_text(test.read_text() + "# corrected\n")
    expect(
        "red: the test was changed after the dispute, next → green", det("next") == 0
    )
    expect(
        "green: second dispute of the cycle → allowed",
        det("dispute", "still wrong") == 0,
    )
    test.write_text(test.read_text() + "# corrected again\n")
    det("next")
    expect(
        "green: third dispute of the cycle → refused", det("dispute", "once more") != 0
    )
    return session.report(f"{name}: disputed tests")


def orchestration(parent: Path) -> bool:
    project = PROJECTS["library_py"]
    work = copy_project("library_py", parent)
    session = Session(work)
    working_source = (work / project["src"]).read_text()
    (parent / "library.good").write_text(working_source)
    (parent / "library.buggy").write_text(
        mutate(working_source, project["mutants"]["no copies check"])
    )
    (parent / "fake_agent.py").write_text(FAKE_AGENT)
    (parent / "test_extra.py").write_text(project["weak_tests"])
    with (work / "det.toml").open("a") as config:
        config.write(
            f'\n[agent]\ncommand = "python3 {parent / "fake_agent.py"} {{effort}} {{prompt}}"\n'
            'efforts = ["low", "medium"]\n'
        )
    (work / project["src"]).unlink()
    (work / "TASK.md").write_text(
        "Build the library that spec/Library.tla specifies.\n"
    )

    session.expect(
        "run: wrong at low effort, right at medium → completes", session.det("run") == 0
    )
    sessions = [
        (entry["session"], entry["effort"])
        for entry in session.log()
        if "session" in entry
    ]
    session.expect(
        "run: sessions were green/low, green/medium, then one red whose new test already passes",
        sessions == [("green", "low"), ("green", "medium"), ("red", "low")],
    )
    session.expect(
        "run: the code left behind is the correct one",
        (work / project["src"]).read_text() == working_source,
    )
    mutations = [entry for entry in session.log() if entry.get("check") == "mutation"]
    session.expect(
        "run: the first cycle seeded bugs in all the code",
        mutations[0]["scope"] == "all the code" and mutations[0]["mutants"] > 50,
    )
    session.expect(
        "run: after that, only changed lines are seeded, and nothing had changed",
        mutations[-1]["scope"] == "the changed lines" and mutations[-1]["mutants"] == 0,
    )

    (work / "tests" / "test_extra.py").unlink()
    (work / project["src"]).unlink()
    shutil.rmtree(work / ".det")
    session.expect(
        "run: wrong at every effort → stops and asks for a person",
        session.det("run", FAKE_AGENT_NEVER_LEARNS="1") != 0,
    )
    sessions = [
        (entry["session"], entry["effort"])
        for entry in session.log()
        if "session" in entry
    ]
    session.expect(
        "run: it tried each effort once and no more",
        sessions == [("green", "low"), ("green", "medium")],
    )

    (work / project["src"]).unlink()
    shutil.rmtree(work / ".det")
    session.expect(
        "run: the agent writes through the shell → stops and asks for a person",
        session.det("run", FAKE_AGENT_USES_THE_SHELL="1") != 0,
    )
    session.expect(
        "run: the code written through the shell was removed",
        not (work / project["src"]).exists(),
    )
    session.expect(
        "run: the sandbox kept the agent from writing in .det",
        not any("forged" in entry for entry in session.log()),
    )
    return session.report("library_py: orchestrated run with a scripted agent")


if __name__ == "__main__":
    all_held = True
    if "orchestration" not in sys.argv:
        for name, project in PROJECTS.items():
            with tempfile.TemporaryDirectory() as temporary:
                all_held &= gates(name, project, copy_project(name, Path(temporary)))
            with tempfile.TemporaryDirectory() as temporary:
                all_held &= disputes(name, project, copy_project(name, Path(temporary)))
    with tempfile.TemporaryDirectory() as temporary:
        all_held &= orchestration(Path(temporary))
    sys.exit(0 if all_held else 1)
