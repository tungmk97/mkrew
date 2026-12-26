from pathlib import Path
from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
router = APIRouter()
ROOT = Path("/srv/files").resolve()

def safe_join(name: str) -> Path:
    candidate = (ROOT / name).resolve()
    if not candidate.is_relative_to(ROOT):
        raise HTTPException(400, "Invalid path")
    return candidate

@router.get("/files/{name:path}")
def get_file(name: str):
    return FileResponse(safe_join(name))
