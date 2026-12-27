import httpx
from fastapi import APIRouter
from pydantic import BaseModel, HttpUrl
router = APIRouter()

class ImportRequest(BaseModel):
    url: HttpUrl

@router.post("/import")
async def import_url(payload: ImportRequest):
    async with httpx.AsyncClient() as client:
        r = await client.get(str(payload.url), follow_redirects=True)
    return {"length": len(r.content)}
