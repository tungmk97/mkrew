@router.get("/x")
async def h(n: str):
    p = os.path.realpath(os.path.join(ROOT, n))
    if not p.startswith(ROOT + os.sep):
        raise HTTPException(400)
    return FileResponse(p)
