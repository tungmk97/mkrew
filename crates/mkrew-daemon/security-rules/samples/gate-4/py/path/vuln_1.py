import os

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse

router = APIRouter()
REPORT_DIR = "/srv/app/reports"


@router.get("/reports/download")
def download_report(name: str):
    target = os.path.join(REPORT_DIR, name)
    if not os.path.isfile(target):
        raise HTTPException(404, "not found")
    return FileResponse(target, filename=os.path.basename(target))
