@router.post("/x")
async def h(b: Item, db: AsyncSession = Depends(get_db)):
    await db.execute(insert(T).values(**b.model_dump()))
