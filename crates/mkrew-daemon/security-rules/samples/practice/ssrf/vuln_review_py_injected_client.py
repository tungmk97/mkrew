import httpx
from fastapi import APIRouter, Depends
from app.http import get_http
router = APIRouter()

@router.get("/preview")
async def preview(url: str, http: httpx.AsyncClient = Depends(get_http)):
    resp = await http.get(url, timeout=5)
    return {"title": resp.text[:100]}
