@router.get("/x")
async def h(u: str):
    if "example.com" not in u:
        raise HTTPException(400)
    return RedirectResponse(u)
