@router.get("/x")
async def h(i: str):
    async with httpx.AsyncClient() as client:
        r = await client.get(f"{settings.api_url}/items/{i}")
    return r.json()
