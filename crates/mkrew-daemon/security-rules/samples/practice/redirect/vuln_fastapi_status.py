@router.get("/x")
async def h(next: str = Query('/')):
    return RedirectResponse(url=next, status_code=303)
