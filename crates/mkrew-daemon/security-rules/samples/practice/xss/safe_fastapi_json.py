@router.get("/x")
async def h(q: str):
    return {"q": q}
