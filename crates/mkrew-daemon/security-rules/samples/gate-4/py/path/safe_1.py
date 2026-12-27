from pathlib import Path

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse

router = APIRouter()
REPORT_DIR = Path("/srv/app/reports").resolve()


@router.get("/statements/download")
def download_statement(name: str):
    target = (REPORT_DIR / name).resolve()
    if not target.is_relative_to(REPORT_DIR) or not target.is_file():
        raise HTTPException(404, "not found")
    return FileResponse(target, filename=target.name)
