import shutil
from pathlib import Path

from fastapi import APIRouter, File, UploadFile

router = APIRouter()
INBOX = Path("/var/lib/portal/inbox")


@router.post("/attachments")
async def add_attachment(document: UploadFile = File(...)):
    destination = INBOX / document.filename
    with destination.open("wb") as sink:
        shutil.copyfileobj(document.file, sink)
    return {"saved": destination.name, "size": destination.stat().st_size}
