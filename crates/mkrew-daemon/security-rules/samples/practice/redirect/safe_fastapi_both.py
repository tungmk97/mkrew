@router.get("/x")
async def h(next: str = '/'):
    if not next.startswith("/") or next.startswith("//"):
        raise HTTPException(400)
    return RedirectResponse(next)
