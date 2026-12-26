import shlex
import subprocess

from fastapi import APIRouter, Header

router = APIRouter(prefix="/system")
LOG_FILE = "/var/log/app/access.log"


@router.get("/traces")
def traces(x_request_id: str = Header(..., max_length=64)):
    command = f"grep -F -e {shlex.quote(x_request_id)} {LOG_FILE} | tail -n 50"
    completed = subprocess.run(command, shell=True, capture_output=True, text=True)
    return {"lines": completed.stdout.splitlines()}
