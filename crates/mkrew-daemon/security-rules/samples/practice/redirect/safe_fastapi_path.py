@router.get("/x")
async def h(i: str):
    return RedirectResponse(f"/items/{i}")
