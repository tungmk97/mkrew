@router.get("/x")
async def h(sort: str = 'id', db: AsyncSession = Depends(get_db)):
    return (await db.execute(select(T).order_by(text(sort)))).all()
