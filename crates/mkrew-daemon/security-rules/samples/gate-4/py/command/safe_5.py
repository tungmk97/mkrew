import re
import subprocess

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()
BRANCH = re.compile(r"[A-Za-z0-9][A-Za-z0-9_./-]{0,80}")


class DeployRequest(BaseModel):
    branch: str


@router.post("/deploy")
def deploy(payload: DeployRequest):
    if not BRANCH.fullmatch(payload.branch):
        raise HTTPException(400, "invalid branch name")
    subprocess.run(
        ["git", "-C", "/srv/site", "fetch", "origin", payload.branch], check=True, timeout=60
    )
    return {"fetched": payload.branch}
