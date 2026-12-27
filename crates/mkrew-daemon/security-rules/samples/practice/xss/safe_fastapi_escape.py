@router.get("/x")
async def h(q: str):
    return HTMLResponse(f"<p>{html.escape(q)}</p>")
