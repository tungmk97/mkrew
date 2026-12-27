@router.get("/x")
async def h(u: str):
    p = urlparse(u)
    if p.hostname == "169.254.169.254":
        raise HTTPException(400)
    return requests.get(u).text
