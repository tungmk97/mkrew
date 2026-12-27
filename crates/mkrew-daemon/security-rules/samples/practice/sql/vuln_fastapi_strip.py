@router.get("/x")
async def h(q: str, db: AsyncSession = Depends(get_db)):
    q = q.strip().lower()
    sql = "SELECT * FROM t WHERE n LIKE '%" + q + "%'"
    return (await db.execute(text(sql))).all()
