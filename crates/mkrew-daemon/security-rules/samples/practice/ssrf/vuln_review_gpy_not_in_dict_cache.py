import httpx
from fastapi import APIRouter
router = APIRouter()
cache = {}
@router.get("/p")
def p(url: str):
    if url not in cache:
        r = httpx.get(url)
        cache[url] = r.text
        return r.text
    return cache[url]
