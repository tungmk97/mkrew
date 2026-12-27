@router.post("/x")
async def h(b: F):
    return Environment().from_string(b.tpl).render()
