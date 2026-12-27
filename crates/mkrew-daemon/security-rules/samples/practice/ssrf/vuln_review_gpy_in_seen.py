import httpx
from fastapi import APIRouter
router = APIRouter()
seen = set()
@router.get("/p")
def p(url: str):
    if url in seen:
        return httpx.get(url, headers={"x": "again"}).text
    seen.add(url)
    return ""
