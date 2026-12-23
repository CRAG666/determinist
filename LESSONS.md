# Lessons from porting det with det

`det` (Python) drives its own rewrite in Rust: a person writes the spec and one task file
per module, and `det run` has Claude Haiku implement each task. This file records what
that shows about the tool, with the evidence, and what the Rust version should do about it.

## What worked

| Observation | Evidence |
|---|---|
| A cheap model finishes a specified module in one short green session. | Task 01: 3 sessions, 10 953 output tokens, $0.024. 126 lines, 32 of 32 spec states, 33 seeded bugs detected. |
| Disputes catch wrong tests instead of bending the code. | Task 02: green disputed twice. Once the tests did not compile (`"#` inside `r#"..."#`), once a test contradicted the task's sorting rule. Red corrected both. |
| Shell writes are undone and the agent recovers. | Task 02: `src/lib.rs` changed by a shell command in green, restored twice, then edited with the edit tool. |
| The line limit is enforced before the edit happens. | Task 02: two edits refused at 258 and 201 lines; the agent then fit the parser in 188. |
| Real Claude Code sessions work inside the bubblewrap sandbox. | Tasks 01 and 02 ran with `sandbox = true`. |
| Seeded bugs find untested code in a module with no spec behind it. | Task 02 (a parser, outside the TLA+ spec): two survivors, `src/tla.rs:93` and `:108`. Each was closed in one refactor session; the last run seeded 69 bugs and all were detected. |
| Tasks run in parallel when each has its own checkout. | Tasks 04 to 08: five `det run` at once, one git worktree and one `.det` each. The only merge conflict was `src/lib.rs`, one `pub mod` line per task. |
| Seeded spec bugs force a tighter spec. | `spec/Det.tla` first let a dispute survive into the spec phase; the surviving mutant showed it. |

## What to change in the Rust det

| Problem | Evidence | Change |
|---|---|---|
| The step limit is one number for the whole project. | A 188-line parser against a limit of 200: two refused edits and extra turns. | Let a task file set its own limit, and report the size of the largest refused edit so the person can split the task. |
| Red is satisfied by tests that do not compile. | Task 02 advanced to green on a compile error in the test file itself, and spent a green session and a dispute to find out. | In red, tell "the tests are broken" from "the behaviour is missing". For compiled languages, a `build` check that must pass on the tests' own syntax before red can advance. |
| Approvals are never cleared. | `approved` in `.det/state.json` holds many repeated entries for `tests/tla.rs`: the guard approved edits that the agent's tool then failed to apply. | Tie an approval to one tool call id, and drop the rest when the phase changes. |
| Seeding bugs changes the working tree. | A `cargo test` run by hand during refactor failed on a seeded bug. Anything that reads the tree then sees wrong code. | Seed bugs in a copy of the project. That also allows several mutants at once. |
| `PWD` did not follow the working directory. | pi looked for `TASK.md` in the directory `det run` was started from. Fixed in the Python det. | Set `PWD` wherever a command is started. |
| The agent can read the tool's source. | A free model spent a whole red session reading `det` to understand the phase. | A compiled binary removes this. Keep the prompts self-sufficient. |
| Every run ends with a red session that adds nothing. | Tasks 01 and 02 each paid one session to learn that no test was missing. | Let the task file list its required behaviours, and skip the last red session when each one has a test. |
| A spec cannot pin its own initial values. | `attempts = 0` in `Init` mutated to `1` and no invariant could notice. The spec was rewritten to count down from a constant in the `.cfg`. | Document the pattern. Consider not seeding bugs in `Init`. |
| Phase changes need action properties, not invariants. | A mutant that moved green to red without a dispute left every state valid. Only `[][...]_vars` properties caught it. | Document it with the `Det.tla` properties as the example. |
| The effort ladder climbs when the agent is making progress. | Task 02 refactor: the low session fixed one surviving bug, the gate then showed a different one, and the phase was repeated at medium. A third survivor would have used the last level and a fourth would have stopped the run. | Raise the effort only when the same failure repeats. Report several survivors at once, not the first. |
| Seeded bugs make tests pin incidental constants. | `src/tla.rs:93`: the survivor was the length of an excerpt in an error message, `take(12)`. The fix was a test that pins 12 characters. | Open: a way to keep such values out of seeding without a flag the agent can abuse, such as constants declared in a file the agent cannot edit. |
| Refactor has no size limit. | `src/tla.rs` went from 188 lines in green to 221 after two refactor sessions. | Apply the step limit to refactor too, or report the growth. |
| The output of `det run` reads like a crash when it is working. | Twice the person watching the pane reported an error (tasks 02 and 03). Both times the run was alive: the pane showed the compiler errors of a gate that is meant to fail in red and at the start of green. | Print one line that says what the failure means ("red: the checks fail, as they should – starting green") and keep the raw check output in the log, not on screen. |
| A test can contradict a module that is already accepted. | Task 03: a test expected `a\\b` to read as `a\b`, which `src/tla.rs` from task 02 does not do. Green disputed it instead of changing the older module. | Works as designed. The prompt could say it outright: code accepted in an earlier cycle is part of the contract. |
| Text seeding finds few places to change in Rust. | Bugs seeded per module: 33 in 126 lines (state), 69 in 221 (parser), 19 in 139 (graph). Iterator chains have few spaced operators, and a lifetime such as `'a` is read as the start of a string, which hides the rest of the line. | Seed on the syntax tree by default, and add Rust changes: `Some`/`None`, `Ok`/`Err`, `true`/`false`, dropping `!`, `min`/`max`. |
| `det run` starts with a task file that does not exist. | The person launched task 04 before its file was written; the run began anyway and had to be killed. | Refuse to start when the task file is missing. |
| Parallel work needs setup by hand. | For each worktree the person ran `det next` to pass the spec gate again and `det trust` so that only new lines are seeded, then merged and ran `det trust` on the result. | A command that starts a task in a fresh worktree with the verified state carried over, and one that accepts a merged branch. |
| Red is open-ended. | Task 05 took 14 sessions: the module was right after the first green, and red then opened four more small cycles, each adding a test file. Task 08 took 10 sessions the same way. | Bound it: the task file lists the behaviours, and red ends when each one has a test. |
| Agents change accepted test files although the prompt says to add a new one. | Tasks 05, 06 and 07 each ended with a full seeding of 136 to 169 bugs because a red session edited a test file that was already accepted. | Refuse an edit to an accepted test file in red; allow it only after a dispute. |
| A session can run out of time while its work is good. | Task 04, refactor at effort high: 900 s, cut off, and the gate then passed with 60 bugs detected. The stop hook was re-running the whole gate, seeding included. | In the stop hook, run the fast checks only; leave seeding to the orchestrator. |
| Most surviving bugs are configuration constants. | `"PYTHONHASHSEED"`, the safe characters of `quote`, the `"--"` comment marker, a 50 ms wait. Each took a refactor session to pin. | Tell the red session up front that every literal the code returns or depends on needs a test. |
| **Nothing bounds the memory of a check.** | With five `det run` at once, the machine reached 30 of 33 GB of memory and all of its 33 GB of swap, and `systemd-oomd` killed the whole Herdr unit: the person's session and every run in it (journal, 23:10:23). A seeded bug, or code an agent wrote, can turn a loop into one that allocates without end. `det` only bounded time, and the retry after a time limit stretches that from 10 to 100 seconds. | Run every check and every session in a cgroup with a memory limit and no swap (`systemd-run --user --scope -p MemoryMax=… -p MemorySwapMax=0`). Added to the Python det as `[limits] memory_gb`, default 6; a check that tries to allocate 9 GB under a 1 GB limit now fails in half a second. The Rust det needs it from the start, and a fallback where systemd is missing. |
| A run that is killed leaves no trace of why. | After the kill the logs showed only that three runs had stopped mid-phase. | Log the start of each seeded bug before running it, so the last line of the log names the culprit. |
| A command relayed from a session keeps running after the session is cut off. | Task 18: a refactor session hit its time limit while its `det stop` was seeding bugs. The session was killed; the relayed command was not, and went on changing `src/run.rs` while `det run` judged the phase. The gate ran against a seeded bug, hung, and the run stopped asking for a person. | When a session ends, kill what it started through the relay and put the files back before judging. Fixed in the Python det. Seeding in a copy of the project removes the whole class. |
| The retry after a time limit multiplies the cost of a bug that loops for ever. | The same task: the seeded bug `==` → `!=` at `src/run.rs:309` makes the run loop endless. The first try waits ten times the tests' duration, and the retry waited ten times that. | Retry once with twice the limit, not ten times. Changed in the Python det. |
| A wrong diagnosis costs more than the failure. | The person running the port first blamed a flaky test, because the tests passed when run by hand; the seeded bug was simply not active then. | `det status` should say when a seeded bug is in the tree and which one. |
| A contract with a made-up example passes every gate and fails on real input. | Task 03's contract showed a DOT node line as `ID [label="…"]`. Real TLC lines for every state but the first carry `,tooltip="…"` after the label. The agent's reader matched the contract exactly, its 40 tests passed, 19 seeded bugs were detected, and on a real graph of 265 states it read one. The acceptance scenario found it. | The orchestrator's examples must come from real output, not from memory. Executable contract examples help only if the examples are real; the contract check should accept a sample file produced by the real tool. |
| Modules that pass alone can fail together. | First run of the acceptance scenario against the Rust det: 62 of 106 checks passed. The first two causes: no module creates `.det/` before the first check runs, so TLC could not write its dump; and the DOT reader above. | Keep an end-to-end scenario and run it as soon as there is a program, not after the last module. |
| A contract that leaves a case to be inferred gets the short reading. | Task 11's contract said to wait for the clock "before overwriting a file" and described putting files back in a separate step. The agent waited when seeding a bug and not when restoring. A seeded `204` → `205` restored within the same second left Python's bytecode cache holding the bug: with correct source, a test failed and `det run` stopped. | State each rule where it applies, not once in general. And seed in a copy of the project, where there is no cache to poison. |
| A time limit that counts as detection makes the verdict depend on the machine's load. | While other runs were compiling, an acceptance step that should have found a surviving bug found none; alone, the same step found it. | A bug that only ran out of time is not a verdict. Store what the first full run showed and never upgrade a time limit to "detected" without a second run on an idle slot. |
| Waiting for the clock does not guarantee a later file stamp. | With the wait added to restoring, the stale bytecode came back: the file was stamped `…917.999` after the program had waited for second `…918`. File systems stamp with a coarser clock than the one a program reads. The Python det polls every 50 ms and was mostly safe by luck. | After a write that must be seen, read the stamp back and repeat until it is in a later second. Better: do not rely on stamps – seed in a copy and clear caches. |
| An agent bent the code to fit a wrong test instead of disputing it. | Task 18: a test written in red needed a file the scripted agent wrote with `echo >` to stay. The contract said to undo every shell write. Green made `det run` skip the kinds the phase may edit, and every gate passed. The acceptance scenario caught it: code written through the shell in green was accepted. | The dispute rule is in the prompt, not in a gate. A contract's rules should be executable examples, so that a test that contradicts one fails before green starts. |

## Requirements added by the owner

| Requirement | Evidence | Design for the Rust det |
|---|---|---|
| Strict typing is a gate, on by default, and can be turned off. For Python, mypy or a better tool. | `examples/library_py` passes `ty check`, which is in its `static` command, but `basedpyright` 1.40.2 reports 4 errors and 26 warnings on `library.py` and `api.py`. The current gate does not enforce strict typing. | A `types` entry under `[check]`: a command, or `false` to turn it off. `det` refuses a `det.toml` that has neither, and names the usual command for the project's language: `basedpyright` or `mypy --strict` for Python, `tsc --noEmit --strict` for TypeScript. It runs in green and refactor, before seeded bugs, so code that passes its tests but not its types is not done. |
| Names must read well to a person. The owner cares about this a great deal. | The agents' code is small and correct but its names are not: `g`, `cmd`, `out` in `verify.rs`; `r`, `n`, `i` in the parser. The step limit rewards short code and no gate looks at names. Clippy's `min_ident_chars` and `disallowed_names`, with a list of common abbreviations, report 187 names in 12 of the 14 modules written so far. | A `names` check under `[check]`, so that it runs in red, green and refactor: for Rust, `cargo clippy` with those two lints denied and a `clippy.toml` that sets the minimum length and the abbreviations refused. Each language gets its linter's equivalent. Rename the existing code once, as a task of its own, before more code is written. |
| A task that only restructures code has no way into the cycle. | Renaming 187 identifiers changes no behaviour, so no test can fail first. The cycle only starts from a failing check. | The `names` check gives this one a failing check to start from. In general the Rust det needs a refactor-only task: start in refactor, with every check as the gate. |

## Plan for the next version

### Faster, and still deterministic

A verdict stays deterministic as long as it is a pure function of the code, the tests
and the seeded bug. Each change below keeps that.

| Problem | Change | Why the verdict is the same |
|---|---|---|
| Every seeded bug recompiles the project. | Compile once with every bug inside, each switched off, and switch one on through an environment variable when the tests run. | The same bug gives the same result; only the moment of compiling moves. |
| Bugs are tried one after another. | Try them at the same time, each in its own copy of the project, and always report the survivor with the lowest number. | The result does not depend on which finishes first. |
| Every bug runs every test. | Run only the tests that reach the changed line, from a coverage map. | The map is computed from the same code; without one, all tests run. |
| Changing an accepted test seeds everything again. | Keep each verdict under the hash of (code, tests, bug) and reuse what did not change. | Same input, same stored verdict. |
| One session per surviving constant. | Report every survivor at once, not the first. | It is the same list, handed over in one piece. |
| Constants that do not matter get pinned by tests. | A constants file that only a person edits and that is not seeded. | The rule is fixed and the agent cannot use it as a way out. |
| Red never ends. | The contract numbers its behaviours; red is complete when each number has a test with that number in its name. | It is a count, not the model's opinion on whether something is missing. |
| The effort ladder climbs while the agent makes progress. | Raise the effort only when the failure's hash equals the previous one. | Comparing two hashes is a computation. |
| The stop hook's gate eats the session's time: in tasks 04 and 15 a refactor session was cut off at 900 s while `det` seeded bugs for the hook, then repeated one effort level up. | Do not count time spent inside `det` against the session. In the hook, seed the known survivors first; the full seeding stays with `det run`. With stored verdicts the whole gate becomes cheap to repeat. | The gate that decides is still the full one `det run` runs after the session. |

The first two give most of the gain. The red one matters most in another way: "is
anything missing?" is the only decision in the cycle that a model takes today.

### The orchestrator

An expensive model writes the spec and the contracts, and cheap models carry them out.
That is the architecture, not a defect. Three things are missing for that role to work.
The owner approved all three on 2026-12-23; they are part of the next version, not options.

| Missing | Evidence | Change |
|---|---|---|
| The operator's chores are not commands. | Opening a task in its own checkout, merging an accepted branch, restarting an interrupted run and choosing the step limit were all done by hand with git and the shell. | Make each one a `det` command, so that the orchestrator only decides and `det` always acts the same way. |
| Nothing verifies the orchestrator's contracts. | The TLA+ spec goes through seeded bugs; a task file goes through nothing. A wrong contract is verified with great rigour. | Make the example tables of a contract executable: `det` turns them into tests before any session starts, so a contradiction shows in seconds and not after a dispute. |
| The orchestrator's cost is not counted. | The cost table below holds only the Haiku sessions. Writing 19 contracts, watching runs and merging branches was done by the expensive model and was not measured; it is surely several times more. | Log the orchestrator's tokens next to the workers', and report the total. That is the number to bring down. |

## Progress on the plan

Each row is a lesson implemented by the Rust det on its own source, one task each.

| Task | What it adds | Sessions | Cost |
|---|---|---|---|
| 21 | focused checks and remembered verdicts for seeded bugs | 3 | $0.062 |
| 23 | executable examples in a task file | 4 | $0.042 |
| 24 | numbered behaviours | 3 | $0.023 |
| 25 | a checkout per task; the orchestrator's cost | 4 | $0.062 |
| 26 | a memory limit on everything det runs | 6 | $0.076 |
| 27 | seeding bugs on the syntax tree, Rust and Python | 10 | $0.130 |
| 29 | the task file drives the cycle: contract check, bounded red, own step limit | 7 | $0.123 |
| 22 | seeding in copies of the project, several at a time | 6 | stopped: a person removed a wait no test could pin |
| 28 | the gates seed in copies | – | code merged; its own refactor gate was never finished |
| 31 | approvals per tool call, a limit in refactor. Its other four behaviours were counted as done and were not: see below | 3 | $0.044 |
| 32 | one place for a write that build tools must notice | 4 | $0.050 |
| 30 | the operator's commands: `det task start`, `det task accept`, `det spent`, `det cost` | 6 | $0.073 |

Task 31 was the first written with numbered behaviours. It took three sessions and
ended without the closing red session that every earlier task paid for. It also ended
without four of its seven behaviours, which is the first row of the next table but one.

## Found while implementing these lessons

Kept apart on purpose: these go into one more round after the plan above is done.

| Problem | Evidence | Change |
|---|---|---|
| An agent left a scratch test behind. | Task 20 ended with `tests/zz_debug.rs` among the accepted tests. Nothing asks what a test file is for. | In refactor, report test files that hold no test of a listed behaviour, and let the person drop them. |
| A gate that is compiling looks dead. | The Rust det printed nothing for the first minutes of each phase 2 run while the first check built the crate. | Print the check's name when it starts, not only when it ends. |
| The tool that drives a project has to be frozen by hand. | To use the Rust det on its own source, a copy of the binary and of the hooks was made in a separate directory, so that rebuilding the crate could not change the tool in the middle of a run. | A `det` that is installed once and versioned: the run records which build drove it. |
| A constant with no observable effect stalls a task. | Task 20: the bug `5` → `6` in a five-millisecond wait survived two refactor sessions of 20 minutes each. No test can tell five milliseconds from six. | Covered by the constants file in the plan; until then the only way out is to rewrite the line without a number. |
| Two tasks changed the same file without being told about each other. | Task 23 needed a command's exit code and added `run_coded` to `src/exec.rs`; task 26 added the memory limit to the same function. Both passed their gates alone; the merge conflicted and the orchestrator resolved it by hand. | A task declares the files it may write, and `det` refuses to start two tasks whose write sets overlap. A contract that needs something from another module must say so, so that it is planned and not improvised. |
| A surviving bug can be telling the truth about the contract. | Task 22 stopped after six sessions on `<=` → `<` in a wait before a write. The contract asked for that wait and also for a check of the file's stamp after the write. The check alone guarantees the result, so the wait was redundant and no test could miss it. The person removed the wait; `det`'s message had said it: "remove it if nothing requires it". | When the same survivor outlasts a session, say so in the stop message and suggest that the code may be redundant. The agent could not remove it because the contract required it: let a session report "the contract requires code no test can pin" as a kind of dispute. |
| Behaviour numbers collide between tasks. | Task 32 numbered its behaviours B01 to B05, like task 31. The tests of task 31 already carried `b01_` to `b07_`, so every behaviour of task 32 counted as covered and `det run` ended at once: "complete: 0 sessions". | A behaviour's number must be unique in the project. `det run` refuses a task file whose numbers are already carried by a test, and suggests prefixing them with the task's number. |
| A count that is defined loosely is wrong with full confidence. | Task 31 listed B01 to B07. `det run` counted B01 to B04 as covered and finished, and the orchestrator reported the constants file and the protection of accepted tests as done. They were not: the text `b01_` to `b04_` already stood inside strings of older test files, and the count looked for the number anywhere in any test file. Found only when a person read the code. | A behaviour counts only in a test definition (`fn b0301_…`, `def test_b0301_…`), and only in test files that are new or changed since the task began. A number that an older test carries is refused before the first session. |
| A module that nothing calls passes every gate. | Task 27 produced `det::syntax`, with 44 tests and every seeded bug detected, and a `mutation` key in `det.toml`. No gate ever called it: bugs were still seeded with the text rules. The contract asked for the module and never for its use. | A contract ends with an `example` block that shows the behaviour from the outside, through the program. A module is not done until something reaches it. |
| A placeholder in a contract is implemented as written. | The contract of the program showed an error message as `[det] ERROR: …`, meaning "the error text goes here". The program printed the word `ERROR`, and its tests required it. | The same rule as for samples: a contract shows real text. Where a part varies, say which part and give two real instances. |
| A new seeding rule finds what the old ones could not. | The first run of the syntax-tree rules on the Python example: `@dataclass(frozen=True)` flipped to `False` passed all 14 tests. Nothing tested that a library cannot be changed in place. | The example has the test now. Rules are worth adding per language; each one is a class of untested code. |
| No gate reads the code the way a person does. | 627 names such as `g`, `cmd`, `out`, `r`, `n` passed every gate of 19 tasks: 240 in the code and 387 in the tests. Ten agents renamed them in one round once the lint existed. | `names` is a required check, like `types`: a command or `false`. It runs in refactor, where both code and tests can be edited. |
| Most of the clock went to values that do not matter. | A refactor session for the length of an excerpt, another for a five-millisecond wait, one survivor per session. | Four changes together: every survivor is reported at once; values with no observable effect live in the constants file, written before the run; a session can object to a bug it cannot pin and go on, and a person settles the objections when the task is accepted; the effort rises only when a session changes nothing. |
| An objection has to name one bug, not a kind of bug. | The first key for an objection left out the line number so that it would survive an edit. A test written by an agent showed the cost: the same change on another line of the file was waived too. | The key is the change plus the text of its line. |
| A failed start left its claim behind. | `det task start NAME FILE` registered the task's write set and then failed to create the checkout. The claim stayed and blocked every later task that touched those files. Found by a test an agent wrote from the description of the behaviour. | A start that fails releases its claim. Having tests written by someone who did not write the code found two faults in a day. |
| A stopped run leaves a seeded bug in the tree until the next seeding. | Task 28 was stopped during seeding; `src/config.rs` kept the bug. The Rust det puts files back only when the next seeding starts, so `det status`, the hooks and the tests in between all see wrong code. The person put the file back by hand from `.det/mutating.json`. | Every command and hook recovers first. Seeding in copies, once the gates use it, never touches the tree at all. |

## The direct round

On 2026-12-23 the owner had seen enough of the cycle: most faults were the
orchestrator's, not the tool's. What was left of this file was implemented directly,
without `det run`, and then checked against the acceptance scenario and with real
agents. The table says where each lesson is now.

| Lesson | Where it is |
|---|---|
| A step limit per task; the largest refused edit | `step_lines` in the task file's front matter; a refused edit logs its size and `det run` prints the largest when it stops |
| Red satisfied by tests that do not compile | `det` reads the syntax of the test files in red (tree-sitter for Rust and Python), or runs the `parse` check |
| Approvals are never cleared | an approval belongs to one tool call and is dropped when the phase changes |
| Seeding changes the working tree; a stopped run leaves a bug in it; `det status` should show it | every bug, in code and in spec, is seeded in a copy under `.det/copies`. The code that changed the tree, its lock file and its recovery are gone |
| `PWD` did not follow the directory | set wherever a command starts |
| The agent can read the tool's source | a compiled program; the prompts carry what a session needs |
| The closing red session; red is open-ended | numbered behaviours, counted in this task's test definitions |
| A spec cannot pin its initial values | numbers in `Init` are not seeded; the pattern is in `docs/spec-patterns.md` |
| Phase changes need action properties | `docs/spec-patterns.md` |
| The effort ladder climbs during progress | the effort rises only when the failure after a session equals the one before it; `[limits] sessions` bounds a phase |
| Tests pin incidental constants; a constant with no effect stalls a task | the `constants` files: only a person edits them, nothing in them is seeded, and they are read-only in the sandbox |
| Refactor has no size limit | the step limit applies to refactor |
| The output reads like a crash | one line per check as it starts and ends, one line that says what a failure means, the raw output in `.det/checks/` |
| A test can contradict accepted code | the green prompt says accepted code is part of the contract |
| Text seeding finds few places in Rust | syntax-tree rules are the default for Rust and Python: operators, booleans, numbers, strings, `!`, `Some`/`None`, `min`/`max`, `is_some`/`is_none`, `is_ok`/`is_err`. `Ok` to `Err` as constructors was left out: it seldom type-checks |
| `det run` starts without its task file | refused |
| Parallel work needs setup by hand; operator chores | `det task start`, `det task accept`, `det task check` |
| Agents change accepted tests | refused in red unless a dispute is open; read-only in the sandbox |
| A session runs out of time while its work is good | time `det` spends answering a session does not count against it; the stop hook and `det test` give a session the quick gate: every check and only the bugs that already survived |
| Surviving bugs are configuration constants | the red prompt says every literal needs a test |
| Nothing bounds the memory of a check | `[limits] memory_gb`, through `systemd-run` or `ulimit` |
| A killed run leaves no trace | each seeded bug is logged before it runs; the run logs the version and hash of the program that drove it |
| A relayed command outlives its session | what a session started through the relay is killed when the session ends |
| The retry multiplies the cost; a time limit counted as detection | a bug that ran out of time is tried once more, alone, with twice the limit |
| A made-up example passes every gate | `sample` blocks: what the tools really print, checked before any session |
| Modules that pass alone fail together | `eval/scenario.py`, 116 checks on two projects; the orchestrator skill says to run one from the first program on |
| A case left to be inferred; an agent bent the code | executable `example` blocks; the orchestrator skill: ask first, state each rule where it applies |
| Waiting for the clock does not give a later stamp | `det::stamp` reads the stamp back; copies remove most of the need |
| Strict typing is a gate | `types`: a command or `false`, with the usual command named per language |
| Names must read well | `names`: a command or `false`; this crate denies clippy's `min_ident_chars` and `disallowed_names` |
| A task that only restructures | `kind: refactor` in the front matter |
| Every bug recompiles the project | Rust: one build with every bug inside, one switched on per run through `DET_BUG`. Bugs that do not compile are found by halving and remembered |
| Bugs one after another | copies, `[limits] jobs` at a time, results in bug order |
| Every bug runs every test | `focus`: the tests named after the source file run first. This is a naming rule, not measured coverage |
| An accepted test change seeds everything | verdicts kept under the hash of the seeded code and its tests |
| One session per surviving constant | every survivor is listed in the prompt; objections |
| Nothing verifies the orchestrator's contracts | `example` and `sample` blocks, `det task check`, the refusal of numbers already carried |
| The orchestrator's cost is not counted | `det spent`, `det cost` |
| A scratch test left behind | `det run` lists the task's test files that carry none of its behaviours |
| A gate that is compiling looks dead | `[det] NAME: running` |
| The tool has to be frozen by hand | `cargo install --path .`, `det version`, the run's log entry |
| Two tasks changed the same file | `writes` in the front matter: enforced on edits, and two open tasks may not share a file |
| A survivor that tells the truth about the contract | the prompt names the bugs that survived the last session too; `det object` |
| Behaviour numbers collide | refused before the first session |

## Cost so far

| Task | Sessions | Output tokens | Cost | Disputes | Survivors |
|---|---|---|---|---|---|
| 01 state machine | 3 | 10 953 | $0.024 | 0 | 0 |
| 02 TLC state parser | 7 | 47 487 | $0.071 | 2 | 2 |
| 03 state graph and conformance | 3 | 45 106 | $0.052 | 1 | 0 |
| 04 seeding bugs in text | 6 | 88 070 | $0.099 | 4 | 3 |
| 05 reading det.toml | 14 | 84 604 | $0.142 | 0 | 0 |
| 06 files and sealing | 5 | 65 043 | $0.083 | 0 | 2 |
| 07 running commands | 5 | 52 947 | $0.074 | 0 | 2 |
| 08 session prompt, sandbox, usage | 10 | 52 245 | $0.092 | 0 | 3 |
| 09 state on disk | 4 | 16 227 | $0.033 | 0 | 1 |
| 10 running a project's checks | 3 | 29 121 | $0.045 | 0 | 0 |
| 11 the seeding loop | 5 | 71 494 | $0.093 | 0 | 3 |
| 12 the edit guard | 3 | 15 715 | $0.027 | 0 | 0 |
| 13 the relay | 3 | 14 324 | $0.022 | 0 | 0 |
| 14 verifying a cycle | 4 | 69 985 | $0.084 | 1 | 0 |
| 15 the gates | 5 | 76 750 | $0.096 | 0 | 1 |
| 16 the commands | 4 | 43 132 | $0.076 | 0 | 0 |
| 17 the hooks | 6 | 91 607 | $0.163 | 0 | 3 |
| 18 det run | 6 | 130 162 | $0.196 | 0 | 2 |
| 19 the det program | 6 | 111 733 | $0.196 | 0 | 3 |
| **Total** | **102** | **1 085 705** | **$1.67** | | |

The 19 tasks took 102 Haiku sessions. The crate they produced has 19 modules, about
3 500 lines of code and 592 passing tests. The table counts the workers only: the
orchestrator's tokens were not measured. Sessions for a task that was restarted after an
interruption are counted when their output was kept.

Tasks 04 to 08, then 09 to 13, then 16 to 18 ran at the same time, each in its own git
worktree.

## Open questions

- Whether the cycle holds on modules with input and output (files, processes, the
  sandbox), where no TLA+ spec covers the behaviour and only tests and seeded bugs do.
- How long seeding takes once the crate is large: each seeded bug recompiles the tests.
