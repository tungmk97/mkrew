@router.get("/x")
async def h(n: str):
    return FileResponse(ROOT / Path(n).name)
