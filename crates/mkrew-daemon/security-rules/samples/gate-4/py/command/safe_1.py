import ipaddress
import subprocess

from fastapi import APIRouter, HTTPException

router = APIRouter(prefix="/diagnostics")


@router.get("/traceroute")
def traceroute(target: str):
    try:
        address = ipaddress.ip_address(target)
    except ValueError:
        raise HTTPException(422, "target must be an IP address")
    result = subprocess.run(
        ["traceroute", "-m", "15", str(address)], capture_output=True, text=True, timeout=30
    )
    return {"hops": result.stdout.splitlines()}
