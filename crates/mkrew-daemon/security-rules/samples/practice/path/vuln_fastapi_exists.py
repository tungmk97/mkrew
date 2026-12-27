@router.get("/x")
async def h(n: str):
    p = ROOT / n
    if not p.exists():
        raise HTTPException(404)
    return p.read_text()
