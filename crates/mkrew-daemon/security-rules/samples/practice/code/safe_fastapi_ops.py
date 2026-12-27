@router.get("/x")
async def h(op: str, a: float):
    return OPS[op](a)
