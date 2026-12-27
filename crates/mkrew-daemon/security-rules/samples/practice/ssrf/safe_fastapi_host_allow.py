@router.get("/x")
async def h(u: str):
    p = urlparse(u)
    if p.scheme != "https" or p.hostname not in ALLOWED:
        raise HTTPException(400)
    return requests.get(u).text
