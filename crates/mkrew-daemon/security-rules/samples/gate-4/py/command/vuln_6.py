import subprocess
from pathlib import Path

from fastapi import APIRouter, HTTPException

router = APIRouter(prefix="/repos")
ROOT = Path("/srv/git")


class GitRunner:
    def __init__(self, repo: Path):
        self.repo = repo

    def log(self, revision: str) -> str:
        line = f"git -C {self.repo} log --oneline -n 20 {revision}"
        return subprocess.run(line, shell=True, capture_output=True, text=True).stdout


@router.get("/{repo_id}/history")
def history(repo_id: int, revision: str = "HEAD"):
    repo = ROOT / str(repo_id)
    output = GitRunner(repo).log(revision)
    if revision.startswith("-") or " " in revision:
        raise HTTPException(400, "bad revision")
    return {"commits": output.splitlines()}
