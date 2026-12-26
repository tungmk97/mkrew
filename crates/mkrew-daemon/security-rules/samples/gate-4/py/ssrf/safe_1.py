import httpx
from fastapi import APIRouter

router = APIRouter()
client = httpx.AsyncClient(base_url="https://api.weather.example", timeout=5)


@router.get("/weather")
async def weather(city: str, units: str = "metric"):
    reply = await client.get("/v2/current", params={"q": city, "units": units})
    reply.raise_for_status()
    return reply.json()
