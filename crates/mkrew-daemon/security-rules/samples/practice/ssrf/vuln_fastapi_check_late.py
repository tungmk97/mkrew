@router.get("/x")
async def h(u: str):
    p = urlparse(u)
    r = requests.get(u)
    if p.hostname not in ALLOWED:
        raise HTTPException(400)
    return r.text
