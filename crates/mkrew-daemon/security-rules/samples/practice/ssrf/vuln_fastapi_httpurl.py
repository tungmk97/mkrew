@router.post("/x")
async def h(body: Hook):
    async with httpx.AsyncClient() as client:
        r = await client.post(str(body.url), json={})
    return r.status_code
