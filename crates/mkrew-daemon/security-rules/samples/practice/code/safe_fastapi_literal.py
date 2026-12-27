@router.post("/x")
async def h(b: F):
    return ast.literal_eval(b.expr)
