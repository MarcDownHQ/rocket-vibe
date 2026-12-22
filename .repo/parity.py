import re
import sys
from pathlib import Path

STATUSES = {"done", "partial", "missing", "mapped", "n/a"}
OWED = {"partial", "missing", "mapped"}


def cells(line):
    return [cell.strip() for cell in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def check(text):
    errors = []
    header = None
    for number, line in enumerate(text.splitlines(), 1):
        if not line.startswith("|"):
            header = None
            continue
        row = cells(line)
        if header is None:
            header = row
            continue
        if set("".join(row)) <= set("-: "):
            continue
        apps = [i for i, name in enumerate(header) if name not in ("Feature", "Notes", "Scope")]
        if len(row) != len(header):
            errors.append(f"{number}: expected {len(header)} cells, found {len(row)}")
            continue
        for i in apps:
            if row[i] not in STATUSES:
                errors.append(f"{number}: {header[i]} status `{row[i]}` is not one of {', '.join(sorted(STATUSES))}")
        note = row[header.index("Notes")] if "Notes" in header else row[-1]
        if any(row[i] in OWED for i in apps) and not note:
            errors.append(f"{number}: a partial, missing or mapped cell needs a note saying what is owed or how")
    return errors


if __name__ == "__main__":
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "brain/parity.md")
    problems = check(path.read_text(encoding="utf-8"))
    for problem in problems:
        print(f"{path}:{problem}")
    raise SystemExit(1 if problems else 0)
