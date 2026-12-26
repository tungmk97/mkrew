@router.get("/x")
async def h(n: str):
    cur = conn.cursor()
    cur.execute("SELECT * FROM t WHERE n = %s", (n,))
    return cur.fetchall()
