import ipaddress
import subprocess

from fastapi import APIRouter, HTTPException, Query

router = APIRouter(prefix="/diagnostics")


@router.get("/ping")
def ping_host(host: str = Query(...)):
    try:
        address = ipaddress.IPv4Address(host)
    except ValueError:
        raise HTTPException(400, "Expected an IPv4 address")
    result = subprocess.run(
        ["ping", "-c", "3", str(address)],
        capture_output=True,
        text=True,
        timeout=20,
    )
    return {"exit_code": result.returncode, "output": result.stdout}
