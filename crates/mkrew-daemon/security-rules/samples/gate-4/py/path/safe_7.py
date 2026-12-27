import os

from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()
IMPORT_DIR = "/srv/imports"


@router.post("/imports")
async def receive_import(sheet: UploadFile = File(...)):
    base = os.path.basename(sheet.filename or "")
    if not base.endswith(".csv") or base.startswith("."):
        raise HTTPException(400, "expected a csv file")
    target = os.path.join(IMPORT_DIR, base)
    with open(target, "wb") as out:
        while chunk := await sheet.read(65536):
            out.write(chunk)
    return {"imported": base}
