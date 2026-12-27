@router.get("/x")
async def h(d: Literal['asc', 'desc'] = 'asc', db=Depends(get_db)):
    return db.execute(text(f"SELECT * FROM t ORDER BY id {d}")).all()
