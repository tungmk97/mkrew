from pathlib import Path
from fastapi import APIRouter, UploadFile
import aiofiles
router = APIRouter()
BASE = Path(__file__).parent / "data"

@router.post("/batches/{batch_id}/files")
async def add_files(batch_id: str, files: list[UploadFile]):
    folder = BASE / batch_id
    folder.mkdir(parents=True, exist_ok=True)
    for f in files:
        async with aiofiles.open(folder / f.filename, "wb") as out:
            await out.write(await f.read())
    return {"count": len(files)}
