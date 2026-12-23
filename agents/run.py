"""Lets a model write the 50 tasks in Flowt, Python and C, and counts tokens.

    python3 agents/run.py flowt python c        all tasks
    python3 agents/run.py flowt --only maze     one task, and shows the programs
    python3 agents/run.py flowt --fresh         the tasks of fresh_tasks.py instead
    python3 agents/run.py --report              the tables for README.md

It needs the `claude` command, `bwrap` and a release build of Flowt. The model
gets the task and an example, for Flowt also docs/guide.md, and no tools. A
Flowt program goes through `flowt fix` first. If a program is wrong the model
sees the error and tries again, up to five times.

A task's tokens are everything the model read and wrote until the program was
right, so a retry counts what came before it again.
"""

import argparse
import json
import os
import re
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fresh_tasks import FRESH
from tasks import TASKS

ROOT = Path(__file__).resolve().parent.parent
RESULTS = Path(__file__).resolve().parent / "results"
ATTEMPTS = 5
NAMES = {"flowt": "Flowt", "python": "Python", "c": "C"}
FILES = {"flowt": "program.flowt", "python": "program.py", "c": "program.c"}


def ask(model, system, prompt):
    """The answer, and how many tokens were read and written."""
    command = ["claude", "-p", "--model", model, "--system-prompt", system, "--tools", ""]
    command += ["--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands"]
    command += ["--no-session-persistence", "--output-format", "json"]
    done = subprocess.run(command, input=prompt, capture_output=True, text=True, timeout=300, cwd=tempfile.gettempdir())
    answer = json.loads(done.stdout)
    if answer["is_error"]:
        raise RuntimeError(answer["result"])
    usage = answer["usage"]
    read = usage["input_tokens"] + usage["cache_creation_input_tokens"] + usage["cache_read_input_tokens"]
    return answer["result"], read, usage["output_tokens"], answer["total_cost_usd"]


def closed(folder, command):
    """A command that can only write in this folder, and has no network."""
    box = ["bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp"]
    box += ["--bind", folder, "/tmp/work", "--chdir", "/tmp/work", "--unshare-all", "--die-with-parent"]
    return box + command


def start(folder, command, input=""):
    try:
        done = subprocess.run(closed(folder, command), input=input.encode(), capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return 1, "", "It was still running after 20 seconds."
    return done.returncode, done.stdout.decode(errors="replace"), done.stderr.decode(errors="replace")


def tidied(language, program):
    """The program after `flowt fix`, which costs no tokens."""
    if language != "flowt":
        return program
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / FILES[language]
        path.write_text(program)
        start(folder, [str(ROOT / "target/release/flowt"), "fix", path.name])
        return path.read_text()


def judge(language, program, cases, solve):
    """Nothing if the program is right, or what is wrong with it."""
    with tempfile.TemporaryDirectory() as build:
        (Path(build) / FILES[language]).write_text(program)
        flowt = str(ROOT / "target/release/flowt")
        command = {
            "flowt": [flowt, "build", "program.flowt"],
            "python": ["python3", "-c", "compile(open('program.py').read(), 'program.py', 'exec')"],
            "c": ["clang", "-O1", "-o", "program", "program.c", "-lm"],
        }[language]
        status, _, errors = start(build, command)
        if status != 0:
            return "build", errors[-3000:]
        run = ["python3", "/tmp/work/.program.py"] if language == "python" else ["/tmp/work/.program"]
        made = Path(build) / ("program.py" if language == "python" else "program")
        for case in cases:
            expected = solve(case)
            with tempfile.TemporaryDirectory() as folder:
                for name, text in case.files.items():
                    (Path(folder) / name).write_text(text)
                place = Path(folder) / Path(run[-1]).name
                place.write_bytes(made.read_bytes())
                place.chmod(0o755)
                status, output, errors = start(folder, run + case.words, case.input)
            tidy = lambda text: [line.rstrip() for line in text.rstrip().splitlines()]
            if status != 0 or tidy(output) != tidy(expected):
                return "output", f"{describe(case, expected)}\n\nIt printed:\n{output[-1500:]}\n{errors[-1500:]}"
    return None


def describe(case, expected):
    parts = []
    for name, text in case.files.items():
        parts.append(f"With this file {name}:\n{text}")
    if case.words:
        parts.append(f"Started with: {' '.join(case.words)}")
    if case.input:
        parts.append(f"With this input:\n{case.input}")
    parts.append(f"It should print:\n{expected}")
    return "\n".join(parts)


def solve_task(language, model, task, overhead, show=False):
    name, text, cases, solve = task
    system = "You write programs. Answer with one whole program in one code block, and nothing else."
    if language == "flowt":
        system += " They are in Flowt, a new language. This is all there is to know about it:\n\n"
        system += (ROOT / "docs/guide.md").read_text()
    prompt = f"Write a program in {NAMES[language]}. {text}\n\nAn example. {describe(cases[0], solve(cases[0]))}"
    result = {"task": name, "tokens": 0, "written": 0, "cost": 0, "attempts": [], "solved": False}
    for _ in range(ATTEMPTS):
        answer, read, wrote, cost = ask(model, system, prompt)
        result["tokens"] += read - overhead + wrote
        result["written"] += wrote
        result["cost"] += cost
        blocks = re.findall(r"```[a-zA-Z]*\n(.*?)```", answer, re.S)
        program = max(blocks, key=len) if blocks else answer
        written, program = program, tidied(language, program)
        wrong = judge(language, program, cases, solve)
        attempt = {"program": program, "wrong": wrong}
        if written != program:
            attempt["before_fix"] = written
        result["attempts"].append(attempt)
        if show:
            print(program, "\n---", wrong)
        if wrong is None:
            result["solved"] = True
            break
        kind = "It doesn't build" if wrong[0] == "build" else "It isn't right yet"
        prompt += f"\n\nYou answered:\n```\n{program}```\n\n{kind}:\n{wrong[1]}\n\nAnswer with the whole program again."
    return result


def report():
    print("| Language | Solved | At the first try | Tokens per task | Of them written |")
    print("|---|---|---|---|---|")
    for path in sorted(RESULTS.glob("*.json"), key=lambda path: ("fresh" in path.name, path.name)):
        done = json.loads(path.read_text())
        results = done["results"]
        solved = [result for result in results if result["solved"]]
        first = [result for result in solved if len(result["attempts"]) == 1]
        tokens = sum(result["tokens"] for result in results) / len(results)
        written = sum(result["written"] for result in results) / len(results)
        kind = ", fresh tasks" if "fresh" in path.name else ""
        print(f"| {NAMES[done['language']]}, {done['model']}{kind} | {len(solved)} of {len(results)} | {len(first)} | {tokens:.0f} | {written:.0f} |")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("languages", nargs="*")
    parser.add_argument("--model", default="haiku")
    parser.add_argument("--only")
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--fresh", action="store_true")
    options = parser.parse_args()
    if options.report:
        return report()
    if "flowt" in options.languages:
        # Before anything costs money. The closed folder hides what is in /tmp.
        with tempfile.TemporaryDirectory() as folder:
            status, _, errors = start(folder, [str(ROOT / "target/release/flowt"), "--version"])
        if status != 0:
            return print(f"The compiler doesn't run in the closed folder: {errors.strip()}")
    # What the command itself adds to every question.
    overhead = ask(options.model, "x", "x")[1] - 2
    tasks = [task for task in (FRESH if options.fresh else TASKS) if options.only in (None, task[0])]
    RESULTS.mkdir(exist_ok=True)
    for language in options.languages:
        with ThreadPoolExecutor(options.workers) as pool:
            work = lambda task: solve_task(language, options.model, task, overhead, bool(options.only))
            results = list(pool.map(work, tasks))
        unsolved = [result["task"] for result in results if not result["solved"]]
        cost = sum(result["cost"] for result in results)
        print(f"{language}: {len(tasks) - len(unsolved)} of {len(tasks)} solved, ${cost:.3f}. Not solved: {unsolved}")
        if not options.only:
            done = {"language": language, "model": options.model, "results": results}
            kind = "-fresh" if options.fresh else ""
            path = RESULTS / f"{language}-{options.model}{kind}.json"
            path.write_text(json.dumps(done, indent=1, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
