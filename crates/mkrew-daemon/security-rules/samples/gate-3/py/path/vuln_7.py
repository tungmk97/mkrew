import aiofiles
from fastapi import APIRouter, HTTPException, Request

router = APIRouter()
NOTES_DIR = "/srv/notes"


@router.put("/notes")
async def save_note(request: Request):
    name = request.query_params.get("name", "")
    name = name.replace("../", "")
    if not name:
        raise HTTPException(400, "name required")
    content = await request.body()
    async with aiofiles.open(f"{NOTES_DIR}/{name}", "wb") as handle:
        await handle.write(content)
    return {"saved": name, "bytes": len(content)}
