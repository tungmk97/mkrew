@router.get("/x")
async def h(next: str = '/'):
    target = next if next in ALLOWED else "/"
    return RedirectResponse(target)
