@router.get("/x")
async def h(n: str):
    p = ROOT / n
    return FileResponse(p) if p.is_file() else None
