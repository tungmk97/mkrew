@router.get("/x")
async def h(u: str):
    if not u.startswith("https://"):
        raise HTTPException(400)
    return requests.get(u).text
