@router.get("/x")
async def h(t: str, db=Depends(get_db)):
    return db.execute(text("SELECT * FROM {}".format(t))).all()
