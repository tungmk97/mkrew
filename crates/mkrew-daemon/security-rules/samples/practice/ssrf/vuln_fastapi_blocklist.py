@router.get("/x")
async def h(u: str):
    if urlparse(u).hostname in BLOCKED:
        raise HTTPException(400)
    return requests.get(u).text
