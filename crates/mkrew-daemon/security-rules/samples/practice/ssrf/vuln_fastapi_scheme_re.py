@router.get("/x")
async def h(u: str):
    if not re.match("^https?://", u):
        raise HTTPException(400)
    return requests.get(u).text
