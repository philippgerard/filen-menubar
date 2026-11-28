"""Copy only locked public sources and their Cargo resolution data into the archive."""
from hashlib import sha256
from pathlib import Path
import json
import re
import shutil
import subprocess
import sys


lockfile, cache, output = map(Path, sys.argv[1:])
registry = "index.crates.io-1949cf8c6b5b557f"
git_commits = set()


def copy(relative):
    destination = output / relative
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(cache / relative, destination)


def sparse_record(crate):
    # Cargo's public sparse index uses one subdirectory per name prefix.
    if len(crate) < 3:
        return Path(str(len(crate)), crate)
    if len(crate) == 3:
        return Path("3", crate[0], crate)
    return Path(crate[:2], crate[2:4], crate)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


index = Path("registry/index", registry)
index_config = json.loads((cache / index / "config.json").read_text())
if index_config != {"dl": "https://static.crates.io/crates", "api": "https://crates.io"}:
    raise ValueError("Unexpected crates.io index configuration")
copy(index / "config.json")

# Read the four quoted fields we use from each top-level package record in the
# checked-in lock. This works on macOS versions of Python without tomllib.
for block in lockfile.read_text().split("[[package]]")[1:]:
    fields = dict(re.findall(r'^(name|version|source|checksum) = "([^"]+)"$', block, re.M))
    name, version = fields["name"], fields["version"]
    source = fields.get("source")
    if source is None:
        continue
    if source.startswith("git+"):
        pinned = re.fullmatch(r"git\+https://github\.com/[\w.-]+/[\w.-]+\?rev=([0-9a-f]{40})#\1", source)
        if not pinned:
            raise ValueError(f"Expected a fully pinned public Git source for {name}")
        git_commits.add(pinned.group(1))
        continue
    if source != "registry+https://github.com/rust-lang/crates.io-index":
        raise ValueError(f"Unexpected crate registry: {source}")
    if not re.fullmatch(r"[\w-]+", name) or not re.fullmatch(r"[\w.+-]+", version):
        raise ValueError(f"Invalid crate name/version: {name} {version}")
    archive = Path("registry/cache", registry, f"{name}-{version}.crate")
    if sha256((cache / archive).read_bytes()).hexdigest() != fields["checksum"]:
        raise ValueError(f"Source checksum mismatch for {name} {version}")
    copy(archive)
    copy(index / ".cache" / sparse_record(name.lower()))

# Fresh bare snapshots keep Git package identity without including any user
# remotes, workstation paths, hooks or unrelated refs from a developer cache.
for commit in sorted(git_commits):
    checkouts = [path for path in (cache / "git/checkouts").glob("*/" + commit[:7] + "*")
                 if git("-C", path, "rev-parse", "HEAD") == commit]
    if len(checkouts) != 1:
        raise ValueError(f"Missing or ambiguous checkout for {commit}")
    checkout = checkouts[0]
    if re.search(r"^160000 ", git("-C", checkout, "ls-tree", "-r", "HEAD"), re.M):
        raise ValueError(f"Submodules need to be included for {checkout.parent.name}")
    db = Path("git/db", checkout.parent.name)
    destination = output / db
    destination.parent.mkdir(parents=True, exist_ok=True)
    git("init", "--bare", "--quiet", "--template=", str(destination))
    git("-C", destination, "-c", "core.logAllRefUpdates=false",
        "fetch", "--quiet", "--depth=1", "--no-tags",
        (cache / db).as_uri(), f"{commit}:refs/heads/source")
    git("-C", destination, "symbolic-ref", "HEAD", "refs/heads/source")
    (destination / "FETCH_HEAD").unlink()
