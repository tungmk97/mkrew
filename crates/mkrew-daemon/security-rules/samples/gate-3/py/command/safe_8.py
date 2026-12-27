import re
import subprocess

from fastapi import FastAPI, HTTPException, Query

app = FastAPI()
REF_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9._/-]{0,80}")


def git(*args: str) -> str:
    return subprocess.check_output(["git", "-C", "/srv/repo", *args], text=True)


@app.get("/repo/history")
def history(ref: str = Query("main"), limit: int = Query(20, ge=1, le=100)):
    if not REF_PATTERN.fullmatch(ref):
        raise HTTPException(400, "Bad ref name")
    log = git("log", f"--max-count={limit}", "--oneline", ref, "--")
    return {"commits": log.splitlines()}
