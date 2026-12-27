@router.get("/x", response_class=HTMLResponse)
async def h(request: Request, q: str):
    return templates.TemplateResponse(request, "s.html", {"q": q})
