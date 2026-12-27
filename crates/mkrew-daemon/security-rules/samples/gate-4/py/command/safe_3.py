import subprocess
from enum import Enum

from fastapi import APIRouter

router = APIRouter()


class Unit(str, Enum):
    nginx = "nginx"
    postgres = "postgresql"
    redis = "redis-server"


@router.get("/units/{unit}")
def unit_state(unit: Unit):
    proc = subprocess.run(["systemctl", "is-active", unit.value], capture_output=True, text=True)
    return {"unit": unit.value, "state": proc.stdout.strip()}
