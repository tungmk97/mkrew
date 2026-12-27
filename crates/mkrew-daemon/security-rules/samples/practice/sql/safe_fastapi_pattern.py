@router.get("/x")
async def h(d: str = Query('asc', pattern='^(asc|desc)$'), db=Depends(get_db)):
    return db.execute(text(f"SELECT * FROM t ORDER BY id {d}")).all()
