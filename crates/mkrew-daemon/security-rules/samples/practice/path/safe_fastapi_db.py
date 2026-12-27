@router.get("/x")
async def h(i: int, db=Depends(get_db)):
    doc = await db.get(Doc, i)
    return FileResponse(doc.path)
