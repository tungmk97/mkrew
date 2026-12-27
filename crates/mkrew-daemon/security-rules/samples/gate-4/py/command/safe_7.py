import subprocess

from fastapi import APIRouter, Query

router = APIRouter()
UPTIME_CMD = "uptime | awk -F'load average:' '{print $2}'"


@router.get("/health/load")
def load_average(precision: int = Query(2, ge=0, le=4)):
    raw = subprocess.check_output(UPTIME_CMD, shell=True, text=True)
    values = [round(float(v), precision) for v in raw.split(",") if v.strip()]
    return {"load": values}
