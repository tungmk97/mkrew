@router.get("/x")
async def h(sort: str = 'id', db=Depends(get_db)):
    col = SORTS.get(sort, "id")
    return db.execute(text(f"SELECT * FROM t ORDER BY {col}")).all()
