import aiohttp
from fastapi import APIRouter, Query

router = APIRouter()
REGIONS = {
    "eu": "https://eu.inventory.internal",
    "us": "https://us.inventory.internal",
}


@router.get("/stock/{sku}")
async def stock(sku: int, region: str = Query("eu")):
    base = REGIONS.get(region, REGIONS["eu"])
    async with aiohttp.ClientSession() as session:
        async with session.get(f"{base}/stock/{sku}") as resp:
            return await resp.json()
