@router.get("/x")
async def h(q: str, db: AsyncSession = Depends(get_db)):
    stmt = select(T).where(T.n.ilike(f"%{q}%"))
    return (await db.scalars(stmt)).all()
