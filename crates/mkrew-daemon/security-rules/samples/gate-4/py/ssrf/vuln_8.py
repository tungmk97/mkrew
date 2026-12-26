import requests
from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()


@router.post("/sitemaps/check")
async def check_sitemap(listing: UploadFile = File(...)):
    lines = (await listing.read()).decode().splitlines()
    if len(lines) > 50:
        raise HTTPException(413, "too many entries")
    results = {}
    for line in lines:
        address = line.strip()
        if address:
            results[address] = requests.head(address, timeout=3).status_code
    return results
