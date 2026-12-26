@router.get("/x")
async def h(next: str = '/'):
    if not next.startswith("/"):
        next = "/"
    return RedirectResponse(next)
