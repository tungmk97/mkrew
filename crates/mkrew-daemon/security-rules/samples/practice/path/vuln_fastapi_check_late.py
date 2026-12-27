@router.get("/x")
async def h(n: str):
    p = os.path.realpath(os.path.join(ROOT, n))
    data = open(p).read()
    if not p.startswith(ROOT):
        raise HTTPException(400)
    return data
