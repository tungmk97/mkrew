@router.get("/x")
async def h(sort: str = 'id', db=Depends(get_db)):
    if sort not in {'id', 'name'}:
        raise HTTPException(400)
    return db.execute(text(f"SELECT * FROM t ORDER BY {sort}")).all()
