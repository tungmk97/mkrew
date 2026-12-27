@router.get("/x")
async def h(n: str):
    p = (ROOT / n).resolve()
    try:
        p.relative_to(ROOT)
    except ValueError:
        raise HTTPException(404)
    return FileResponse(p)
