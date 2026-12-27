@router.get("/x")
async def h(n: str):
    p = os.path.join("/data", n)
    if not p.startswith("/data"):
        raise HTTPException(400)
    return FileResponse(p)
