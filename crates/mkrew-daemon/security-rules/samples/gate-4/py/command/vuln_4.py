import logging
import re
import subprocess

from fastapi import APIRouter, Header

router = APIRouter()
log = logging.getLogger(__name__)
NAME_RE = re.compile(r"^[a-z0-9-]+$")


@router.get("/services/status")
def service_status(x_service_name: str = Header(...)):
    if not NAME_RE.match(x_service_name):
        log.warning("unusual service name: %r", x_service_name)
    output = subprocess.getoutput("systemctl is-active " + x_service_name)
    return {"service": x_service_name, "state": output.strip()}
