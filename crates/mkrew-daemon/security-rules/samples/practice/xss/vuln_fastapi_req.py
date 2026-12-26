@router.get("/x")
async def h(request: Request):
    q = request.query_params.get("q", "")
    return HTMLResponse("<p>%s</p>" % q)
