import subprocess
from fastapi import APIRouter, HTTPException
router = APIRouter()

@router.get("/git/log")
def git_log(path: str):
    result = subprocess.run(["git", "log", "-n", "5", "--", path], cwd="/srv/repo", capture_output=True, text=True)
    if result.returncode:
        raise HTTPException(400, result.stderr)
    return result.stdout.splitlines()
