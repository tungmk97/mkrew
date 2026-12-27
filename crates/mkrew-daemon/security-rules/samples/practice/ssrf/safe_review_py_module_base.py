import os
import httpx
from fastapi import APIRouter
router = APIRouter()
base_url = os.getenv("SEARCH_URL", "http://search:9200")

@router.get("/search")
async def search(q: str, index: str = "docs"):
    async with httpx.AsyncClient() as client:
        r = await client.get(f"{base_url}/{index}/_search", params={"q": q})
    return r.json()
