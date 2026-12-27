@router.get("/x")
async def h(u: str):
    async with aiohttp.ClientSession() as session:
        async with session.get(u) as r:
            return await r.text()
