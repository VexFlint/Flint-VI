"""Copy the built shader-replace folder for a package, without retired shaders.

apps/larp's build script compiles every source in shaders/replace/, retired
ones included. crates/larp-gpu/src/retired_shaders.rs lists the replacements
that shipped broken and are no longer shipped; scripts/build-release.ps1 leaves
them out of a package, so a clean install does not log "is retired" on boot.
This does the same for CI and release packaging: it copies the replacement
files (.dxil and the binding metadata, nvidia-od/ included) except the files
named after a RETIRED entry.

Usage: stage_shader_replace.py <built-folder> <destination> [retired_shaders.rs]

The destination must not exist. Fails closed: the RETIRED list must be found
once and every entry must be a valid shader name, as in build-release.ps1.
"""

from __future__ import annotations

import re
import shutil
import sys
from pathlib import Path

EXTENSIONS = {".dxil", ".views", ".interface", ".cbvs", ".srvs", ".tsrvs", ".tuavs"}
ENTRY = re.compile(r'^"([0-9a-f]{16}\.(?:compute|pixel|vertex|mesh))"$')
LIST = re.compile(r"^[ \t]*const RETIRED:\s*&\[&str\]\s*=\s*&\[(.*?)\];", re.DOTALL | re.MULTILINE)


def retired_stems(source: str) -> set[str]:
    code = re.sub(r"//[^\n]*", "", source)
    blocks = LIST.findall(code)
    if len(blocks) != 1:
        raise SystemExit("Expected one RETIRED shader list in retired_shaders.rs.")
    stems = set()
    for entry in blocks[0].split(","):
        entry = entry.strip()
        if not entry:
            continue
        match = ENTRY.match(entry)
        if not match:
            raise SystemExit(f"Invalid RETIRED shader entry in retired_shaders.rs: {entry!r}.")
        stems.add(match.group(1))
    if not stems:
        raise SystemExit("The RETIRED shader list in retired_shaders.rs is empty.")
    return stems


def stage(built: Path, dest: Path, retired: set[str]) -> tuple[int, int]:
    if not built.is_dir():
        raise SystemExit(f"Missing {built}: build larp first.")
    if dest.exists():
        raise SystemExit(f"{dest} already exists.")
    kept = skipped = 0
    for path in sorted(built.rglob("*")):
        if not path.is_file() or path.suffix.lower() not in EXTENSIONS:
            continue
        relative = path.relative_to(built)
        # The retired names are top-level files; nvidia-od/ holds another build
        # of a live shader.
        if len(relative.parts) == 1 and path.stem.lower() in retired:
            skipped += 1
            continue
        target = dest / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
        kept += 1
    return kept, skipped


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print(__doc__, file=sys.stderr)
        return 2
    built, dest = Path(argv[1]), Path(argv[2])
    rs = Path(argv[3]) if len(argv) == 4 else Path(__file__).resolve().parents[2] / "crates/larp-gpu/src/retired_shaders.rs"
    retired = retired_stems(rs.read_text(encoding="utf-8"))
    kept, skipped = stage(built, dest, retired)
    if kept == 0:
        raise SystemExit(f"No shader replacement files found in {built}.")
    print(f"Staged {kept} shader replacement files to {dest}; left out {skipped} retired (list has {len(retired)} entries).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
