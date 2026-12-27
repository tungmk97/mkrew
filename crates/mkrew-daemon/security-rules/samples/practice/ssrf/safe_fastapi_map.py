@router.get("/x")
async def h(k: str):
    u = SERVICES.get(k)
    if u is None:
        raise HTTPException(404)
    return requests.get(u).json()
