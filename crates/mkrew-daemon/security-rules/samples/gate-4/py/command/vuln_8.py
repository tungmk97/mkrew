import shlex
import subprocess
from pathlib import Path

from fastapi import APIRouter
from pydantic import BaseModel

router = APIRouter()


class SearchJob(BaseModel):
    pattern: str
    logfile: str = "app.log"


@router.post("/logs/search")
def search_logs(job: SearchJob):
    filename = Path(job.logfile).name
    quoted_pattern = shlex.quote(job.pattern)
    command = f"grep -F -- {quoted_pattern} /var/log/shop/{filename} | tail -n 100"
    proc = subprocess.Popen(command, shell=True, stdout=subprocess.PIPE, text=True)
    out, _ = proc.communicate(timeout=20)
    return {"lines": out.splitlines()}
