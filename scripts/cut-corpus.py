"""Run every program of the Cut corpus on one of Idyll's runtimes.

    python scripts/cut-corpus.py cut-corpus glade
    python scripts/cut-corpus.py cut-corpus silo

Each `.cut` is run with `glade run` or `silo run` (the runtime IDYLL_GLADE or
IDYLL_SILO names, or the one on the path), and what it prints, its answer and
its exit status are held to its `.expect`, which the reference interpreter
wrote (see cut-corpus/README.md). A program marked nondeterministic is held to
its exit status alone. On Silo the output need only end with what is
expected, in case its build writes lines of its own before the program's. As
many are run at once as there are cores (a program is a process, or two that
build it first), and what is said is in order all the same: how many passed in
each group, and the first failures. Exits non-zero if any failed, or if there
was nothing to run.
"""

import collections
import concurrent.futures
import os
import pathlib
import shutil
import subprocess
import sys


def expected(text):
    lines = text.splitlines()
    prints = [l[len("prints: "):] for l in lines if l.startswith("prints: ")]
    answer = next((l[len("answer: "):] for l in lines if l.startswith("answer: ")), None)
    code = int(next((l[len("exit: "):] for l in lines if l.startswith("exit: ")), "0"))
    printed = "".join(p + "\n" for p in prints)
    # no newline ends the last line printed: the answer follows it on its line
    if "unterminated" in lines:
        printed = printed[:-1]
    return printed + (answer or ""), code, "nondeterministic" in lines


def run(exe, runtime, cut):
    """Whether the program `cut` does what its `.expect` says, and if not, why."""
    want, code, nondet = expected(cut.with_suffix(".expect").read_text(encoding="utf-8"))
    args = [exe, "run", str(cut)]
    try:
        r = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", timeout=120, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return False, "timed out"
    got = r.stdout.replace("\r\n", "\n")
    same = got.endswith(want) if runtime == "silo" else got == want
    if r.returncode == code and (nondet or same):
        return True, ""
    # (a runtime says what went wrong last, after what it says of its build)
    said = (r.stderr.strip().splitlines() or [""])[-1][:160]
    return False, f"wanted {want[-80:]!r} and exit {code}, got {got[-80:]!r} and exit {r.returncode}; {said}"


def main():
    root = pathlib.Path(sys.argv[1])
    runtime = sys.argv[2] if len(sys.argv) > 2 else "glade"
    exe = os.environ.get(f"IDYLL_{runtime.upper()}") or shutil.which(runtime)
    if exe is None:
        sys.exit(f"no `{runtime}` on the path, and IDYLL_{runtime.upper()} names none")
    groups = ["pure", "world", "handlers"]
    programs = [(group, cut) for group in groups for cut in sorted((root / group).glob("*.cut"))]
    if not programs:
        sys.exit(f"no programs in {root}")
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as threads:
        ran = list(threads.map(lambda p: run(exe, runtime, p[1]), programs))
    results = collections.Counter((group, ok) for (group, _), (ok, _) in zip(programs, ran))
    failures = [(group, cut.name, why) for (group, cut), (ok, why) in zip(programs, ran) if not ok]
    for group in groups:
        print(f"{runtime} {group}: {results[(group, True)]} pass, {results[(group, False)]} fail")
    for f in failures[:15]:
        print("  ", f)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
