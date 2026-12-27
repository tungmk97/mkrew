import aiohttp
from fastapi import FastAPI, Query

app = FastAPI()
GEOCODER = "https://nominatim.openstreetmap.org/search"


@app.get("/geocode")
async def geocode(q: str = Query(..., max_length=200)):
    params = {"q": q, "format": "json", "limit": "5"}
    async with aiohttp.ClientSession() as session:
        async with session.get(GEOCODER, params=params) as response:
            matches = await response.json()
    return [{"name": m["display_name"], "lat": m["lat"], "lon": m["lon"]} for m in matches]
