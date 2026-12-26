@router.post("/x")
async def h(f: Filter, db=Depends(get_db)):
    parts = []
    if f.name:
        parts.append(f"name = '{f.name}'")
    sql = "SELECT * FROM t WHERE " + " AND ".join(parts)
    return db.execute(text(sql)).all()
