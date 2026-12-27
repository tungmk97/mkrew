import subprocess

from fastapi import APIRouter, Query

router = APIRouter(prefix="/diagnostics")


@router.get("/ping")
def ping_host(host: str = Query(..., max_length=200)):
    result = subprocess.run(
        f"ping -c 3 {host}",
        shell=True,
        capture_output=True,
        text=True,
        timeout=20,
    )
    return {"exit_code": result.returncode, "output": result.stdout}
