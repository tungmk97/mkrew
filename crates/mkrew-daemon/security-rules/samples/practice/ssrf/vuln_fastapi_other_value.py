@router.get("/x")
async def h(u: str, kind: str):
    if kind not in ALLOWED:
        raise HTTPException(400)
    return requests.get(u).text
