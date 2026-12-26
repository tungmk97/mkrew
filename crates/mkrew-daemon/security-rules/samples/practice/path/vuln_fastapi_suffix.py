@router.get("/x")
async def h(n: str):
    if not n.endswith(".pdf"):
        raise HTTPException(400)
    return FileResponse(f"/data/{n}")
