@router.get("/x", response_class=HTMLResponse)
async def h(q: str):
    return f"<p>{q}</p>"
