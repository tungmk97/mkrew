@router.post("/x")
async def h(b: Item):
    async with httpx.AsyncClient(base_url=settings.url) as client:
        r = await client.post("/items", json=b.model_dump())
    return r.json()
