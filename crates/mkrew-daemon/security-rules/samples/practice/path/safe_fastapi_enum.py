class Kind(str, Enum):
    a = "a"

@router.get("/x")
async def h(k: Kind):
    return FileResponse(f"/data/{k.value}.csv")
