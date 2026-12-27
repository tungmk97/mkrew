import os
import subprocess

from fastapi import APIRouter
from pydantic import BaseModel, Field

router = APIRouter()


class BuildRequest(BaseModel):
    build_number: int = Field(ge=1)
    release_notes: str = Field(max_length=2000)


@router.post("/builds")
def start_build(req: BuildRequest):
    env = {**os.environ, "RELEASE_NOTES": req.release_notes}
    completed = subprocess.run(
        ["/opt/ci/build.sh", str(req.build_number)],
        env=env,
        capture_output=True,
        text=True,
    )
    return {"exit_code": completed.returncode}
