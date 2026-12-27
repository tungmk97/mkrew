import subprocess

from fastapi import APIRouter, HTTPException, Request

router = APIRouter()
ALLOWED_PREFIXES = ("status", "log", "show")


@router.post("/repo/query")
async def repo_query(request: Request):
    payload = await request.json()
    action = str(payload.get("action", ""))
    if not action.startswith(ALLOWED_PREFIXES):
        raise HTTPException(403, "Read-only actions only")
    completed = subprocess.run(
        ["bash", "-lc", f"git -C /srv/repo {action}"],
        capture_output=True,
        text=True,
    )
    return {"stdout": completed.stdout, "stderr": completed.stderr}
