@router.get("/x")
async def h(ids: list[str] = Query(...), conn=Depends(get_conn)):
    marks = ", ".join(f"${i}" for i, _ in enumerate(ids, 1))
    return await conn.fetch(f"SELECT * FROM t WHERE id IN ({marks})", *ids)
