@router.post("/x")
async def h(b: F):
    return eval(b.expr, {"__builtins__": {}})
