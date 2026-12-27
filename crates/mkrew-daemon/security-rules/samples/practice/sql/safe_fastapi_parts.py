@router.get("/x")
async def h(n: str | None = None, db=Depends(get_db)):
    parts, args = [], {}
    if n:
        parts.append("name = :n")
        args["n"] = n
    sql = "SELECT * FROM t WHERE " + " AND ".join(parts)
    return db.execute(text(sql), args).all()
